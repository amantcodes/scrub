mod clip;
mod image;
mod pii;
mod text;
mod url;

use clap::Parser;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

/// scrub -- strip invisible tracking chars, URL trackers, image metadata,
/// and PII from text/images before you paste or upload them anywhere.
/// 100% local. No network calls, ever.
#[derive(Parser, Debug)]
#[command(name = "scrub", version, about, long_about = None)]
struct Cli {
    /// Read from and write back to the system clipboard instead of
    /// stdin/stdout. Requires a build with `--features clip`.
    #[arg(long)]
    clip: bool,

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

    /// Output path. Required alongside --image. In text mode, if omitted,
    /// output goes to stdout (or back to the clipboard with --clip).
    #[arg(long, value_name = "PATH")]
    out: Option<PathBuf>,

    /// Suppress the human-readable summary written to stderr.
    #[arg(long)]
    quiet: bool,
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
    let cli = Cli::parse();

    if let Some(image_path) = &cli.image {
        run_image_mode(image_path, &cli.out, cli.quiet)
    } else {
        run_text_mode(&cli)
    }
}
