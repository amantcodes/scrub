mod clip;
mod image;
mod pii;
mod text;
mod url;

use clap::Parser;
use serde::Deserialize;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// scrub -- strip invisible tracking chars, URL trackers, image metadata,
/// and PII from text/images before you paste or upload them anywhere.
/// 100% local. No network calls, ever.
#[derive(Parser, Debug)]
#[command(name = "scrub", version, about, long_about = None)]
struct Cli {
    /// Load default options from a TOML configuration file.
    #[arg(long, value_name = "PATH")]
    config: Option<PathBuf>,

    /// Read from and write back to the system clipboard instead of
    /// stdin/stdout. Requires a build with `--features clip`.
    #[arg(long)]
    clip: bool,

    /// Scrub supported text files under this directory into the directory
    /// supplied with --out, preserving relative paths.
    #[arg(long, value_name = "DIR", conflicts_with_all = ["clip", "image"])]
    recursive: Option<PathBuf>,

    /// Also redact emails, API keys/tokens, JWTs, and internal IPv4
    /// addresses found in the text.
    #[arg(long)]
    scrub_pii: bool,

    /// Skip folding lookalike homoglyphs (Cyrillic/Greek letters that
    /// render identically to Latin ones) back to plain ASCII.
    #[arg(long)]
    keep_homoglyphs: bool,

    /// Skip stripping tracking query parameters (utm_*, fbclid, etc.)
    /// from URLs found in the text.
    #[arg(long)]
    keep_url_trackers: bool,

    /// Path to a PNG or JPEG image to scrub. When set, text-mode flags
    /// are ignored and image metadata stripping runs instead.
    #[arg(long, value_name = "PATH")]
    image: Option<PathBuf>,

    /// Output path. Required with --image or --recursive. In text mode,
    /// if omitted, output goes to stdout (or back to the clipboard).
    #[arg(long, value_name = "PATH")]
    out: Option<PathBuf>,

    /// Suppress the human-readable summary written to stderr.
    #[arg(long)]
    quiet: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    scrub_pii: bool,
    keep_homoglyphs: bool,
    keep_url_trackers: bool,
    quiet: bool,
}

fn load_config(path: Option<&Path>) -> Result<Config, String> {
    let Some(path) = path else {
        return Ok(Config::default());
    };
    let contents = std::fs::read_to_string(path)
        .map_err(|e| format!("couldn't read config {}: {}", path.display(), e))?;
    toml::from_str(&contents).map_err(|e| format!("invalid config {}: {}", path.display(), e))
}

fn supported_text_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "txt" | "md" | "csv" | "json" | "yaml" | "yml" | "toml" | "log"
            )
        })
        .unwrap_or(false)
}

fn run_recursive_mode(input_dir: &Path, output_dir: &Path, cli: &Cli) -> ExitCode {
    if !input_dir.is_dir() {
        eprintln!(
            "scrub: recursive input is not a directory: {}",
            input_dir.display()
        );
        return ExitCode::FAILURE;
    }
    if let Err(e) = std::fs::create_dir_all(output_dir) {
        eprintln!(
            "scrub: couldn't create output directory {}: {}",
            output_dir.display(),
            e
        );
        return ExitCode::FAILURE;
    }
    let input_abs = match std::fs::canonicalize(input_dir) {
        Ok(path) => path,
        Err(error) => {
            eprintln!("scrub: couldn't resolve {}: {}", input_dir.display(), error);
            return ExitCode::FAILURE;
        }
    };
    let output_abs = match std::fs::canonicalize(output_dir) {
        Ok(path) => path,
        Err(error) => {
            eprintln!(
                "scrub: couldn't resolve {}: {}",
                output_dir.display(),
                error
            );
            return ExitCode::FAILURE;
        }
    };
    if output_abs.starts_with(&input_abs) || input_abs == output_abs {
        eprintln!("scrub: --out directory must be outside the recursive input directory");
        return ExitCode::FAILURE;
    }
    let mut pending = vec![input_dir.to_path_buf()];
    let mut processed = 0usize;
    while let Some(dir) = pending.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) => {
                eprintln!("scrub: couldn't read {}: {}", dir.display(), e);
                return ExitCode::FAILURE;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    eprintln!("scrub: couldn't read directory entry: {}", e);
                    return ExitCode::FAILURE;
                }
            };
            let path = entry.path();
            let kind = match entry.file_type() {
                Ok(kind) => kind,
                Err(e) => {
                    eprintln!("scrub: couldn't inspect {}: {}", path.display(), e);
                    return ExitCode::FAILURE;
                }
            };
            if kind.is_dir() {
                pending.push(path);
                continue;
            }
            if !kind.is_file() || !supported_text_file(&path) {
                continue;
            }
            let relative = match path.strip_prefix(input_dir) {
                Ok(relative) => relative,
                Err(e) => {
                    eprintln!("scrub: couldn't map {}: {}", path.display(), e);
                    return ExitCode::FAILURE;
                }
            };
            let dest = output_dir.join(relative);
            let input = match std::fs::read_to_string(&path) {
                Ok(input) => input,
                Err(e) => {
                    eprintln!(
                        "scrub: couldn't read {} as UTF-8 text: {}",
                        path.display(),
                        e
                    );
                    return ExitCode::FAILURE;
                }
            };
            if let Some(parent) = dest.parent() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    eprintln!("scrub: couldn't create {}: {}", parent.display(), e);
                    return ExitCode::FAILURE;
                }
            }
            let (cleaned, report) = scrub_text_pipeline(&input, cli);
            if let Err(e) = std::fs::write(&dest, cleaned) {
                eprintln!("scrub: couldn't write {}: {}", dest.display(), e);
                return ExitCode::FAILURE;
            }
            if !report.is_empty() && !cli.quiet {
                eprint_report(
                    &report
                        .iter()
                        .map(|line| format!("{}: {}", relative.display(), line))
                        .collect::<Vec<_>>(),
                    false,
                );
            }
            processed += 1;
        }
    }
    eprint_report(
        &[format!(
            "scrubbed {} text file(s) into {}",
            processed,
            output_dir.display()
        )],
        cli.quiet,
    );
    ExitCode::SUCCESS
}

fn eprint_report(lines: &[String], quiet: bool) {
    if quiet || lines.is_empty() {
        return;
    }
    for l in lines {
        eprintln!("scrub: {}", l);
    }
}

fn run_image_mode(image_path: &PathBuf, out_path: &Option<PathBuf>, quiet: bool) -> ExitCode {
    let Some(out_path) = out_path else {
        eprintln!("scrub: --out <PATH> is required when using --image");
        return ExitCode::FAILURE;
    };

    let data = match std::fs::read(image_path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("scrub: couldn't read {}: {}", image_path.display(), e);
            return ExitCode::FAILURE;
        }
    };

    let start = std::time::Instant::now();
    let (cleaned, stripped) = match image::strip_metadata(&data) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("scrub: {}", e);
            return ExitCode::FAILURE;
        }
    };
    let elapsed = start.elapsed();

    if let Err(e) = std::fs::write(out_path, &cleaned) {
        eprintln!("scrub: couldn't write {}: {}", out_path.display(), e);
        return ExitCode::FAILURE;
    }

    eprint_report(
        &[format!(
            "stripped {} metadata segment(s) in {:.3}ms -> {}",
            stripped,
            elapsed.as_secs_f64() * 1000.0,
            out_path.display()
        )],
        quiet,
    );
    ExitCode::SUCCESS
}

fn scrub_text_pipeline(input: &str, cli: &Cli) -> (String, Vec<String>) {
    let mut report = Vec::new();

    let (after_text, text_report) = text::scrub_text(input, !cli.keep_homoglyphs);
    if text_report.invisible_removed > 0 {
        report.push(format!(
            "removed {} invisible tracking character(s)",
            text_report.invisible_removed
        ));
    }
    if text_report.spaces_normalized > 0 {
        report.push(format!(
            "normalized {} disguised space character(s)",
            text_report.spaces_normalized
        ));
    }
    if text_report.homoglyphs_normalized > 0 {
        report.push(format!(
            "folded {} homoglyph character(s) to ASCII",
            text_report.homoglyphs_normalized
        ));
    }

    let after_url = if cli.keep_url_trackers {
        after_text
    } else {
        let (cleaned, removed) = url::clean_urls_in_text(&after_text);
        if removed > 0 {
            report.push(format!("stripped {} URL tracking parameter(s)", removed));
        }
        cleaned
    };

    let final_text = if cli.scrub_pii {
        let (cleaned, pii_report) = pii::scrub_pii(&after_url);
        for (name, n) in &pii_report.counts {
            if *n > 0 {
                report.push(format!("redacted {} {} match(es)", n, name));
            }
        }
        cleaned
    } else {
        after_url
    };

    (final_text, report)
}

fn run_text_mode(cli: &Cli) -> ExitCode {
    let input = if cli.clip {
        match clip::read() {
            Ok(s) => s,
            Err(e) => {
                eprintln!("scrub: {}", e);
                return ExitCode::FAILURE;
            }
        }
    } else {
        let mut buf = String::new();
        if let Err(e) = io::stdin().read_to_string(&mut buf) {
            eprintln!("scrub: couldn't read stdin: {}", e);
            return ExitCode::FAILURE;
        }
        buf
    };

    let (cleaned, report) = scrub_text_pipeline(&input, cli);

    if cli.clip {
        if let Err(e) = clip::write(&cleaned) {
            eprintln!("scrub: {}", e);
            return ExitCode::FAILURE;
        }
        let mut lines = report;
        lines.push("clipboard updated in place".to_string());
        eprint_report(&lines, cli.quiet);
    } else if let Some(out_path) = &cli.out {
        if let Err(e) = std::fs::write(out_path, &cleaned) {
            eprintln!("scrub: couldn't write {}: {}", out_path.display(), e);
            return ExitCode::FAILURE;
        }
        eprint_report(&report, cli.quiet);
    } else {
        if let Err(e) = io::stdout().write_all(cleaned.as_bytes()) {
            eprintln!("scrub: couldn't write stdout: {}", e);
            return ExitCode::FAILURE;
        }
        eprint_report(&report, cli.quiet);
    }

    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let mut cli = Cli::parse();
    let config = match load_config(cli.config.as_deref()) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("scrub: {}", error);
            return ExitCode::FAILURE;
        }
    };
    cli.scrub_pii |= config.scrub_pii;
    cli.keep_homoglyphs |= config.keep_homoglyphs;
    cli.keep_url_trackers |= config.keep_url_trackers;
    cli.quiet |= config.quiet;

    if let Some(input_dir) = &cli.recursive {
        let Some(output_dir) = &cli.out else {
            eprintln!("scrub: --out <DIR> is required with --recursive");
            return ExitCode::FAILURE;
        };
        return run_recursive_mode(input_dir, output_dir, &cli);
    }

    if let Some(image_path) = &cli.image {
        run_image_mode(image_path, &cli.out, cli.quiet)
    } else {
        run_text_mode(&cli)
    }
}
