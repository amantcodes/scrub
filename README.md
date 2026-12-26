# scrub

[![Latest release](https://img.shields.io/github/v/release/amantcodes/scrub)](https://github.com/amantcodes/scrub/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)

**Clean text, links, and image metadata before you share them.** `scrub`
removes invisible tracking characters, URL trackers, image metadata, and
optionally PII—all locally, with no network calls.

No network calls. Ever. The default build is a single local binary with no
clipboard or display-server dependencies.

## Quick start

Download the archive for your platform from
[GitHub Releases](https://github.com/amantcodes/scrub/releases/latest),
extract it, and place `scrub` (or `scrub.exe`) on your `PATH`.

```sh
printf 'Share https://example.com?utm_source=mail\n' | scrub
scrub --image screenshot.png --out clean-screenshot.png
```

For source installs, the crates.io package is named `scrub-local` because
the names `scrub` and `scrub-cli` are already registered. Once published,
install it with `cargo install scrub-local`; the executable is still named
`scrub`.

## Why

Copy-pasted text and screenshots carry more hidden baggage than people
realize:

- **Invisible Unicode**: zero-width spaces/joiners (`\u200B`, `\u200D`),
  directional-override controls, and variation-selector steganography are
  used to watermark and trace copied text.
- **Disguised whitespace**: non-breaking spaces and other lookalike space
  characters are sometimes swapped in as a fingerprint.
- **Homoglyphs**: Cyrillic/Greek letters that render identically to Latin
  ones can hide inside otherwise-normal-looking text.
- **URL telemetry**: `utm_*`, `fbclid`, `gclid`, `si`, `msclkid`, etc. leak
  cross-platform identity every time you share a link.
- **Image metadata**: EXIF (camera make/model), GPS coordinates, and
  embedded ICC color profiles can fingerprint the exact device that took a
  screenshot or photo.
- **Leaked secrets**: emails, live API keys, JWTs, and internal IPs get
  pasted into prompts and public repos constantly, by accident.

`scrub` handles all of it locally in one pass, in milliseconds.

## Install / Build

To build from source, install Rust 1.74 or newer:

```bash
# Core build: text + URL + PII + image scrubbing, no clipboard, no GUI deps
cargo build --release

# Optional: also enable --clip (reads/writes the system clipboard)
cargo build --release --features clip
```

The binary lands at `target/release/scrub`.

## Usage

```bash
# Clean text straight from the system clipboard (requires --features clip build)
scrub --clip

# Pipe text or prompt data through before it hits an LLM tool or a paste
cat sensitive_prompt.txt | scrub | llm-cli

# Also redact emails, API keys, JWTs, and internal IPs
cat sensitive_prompt.txt | scrub --scrub-pii

# Scrub an image before uploading it to a public repo
scrub --image screenshot.png --out clean_screenshot.png

# Scrub supported text files recursively into a separate output tree
scrub --recursive ./notes --out ./clean-notes --scrub-pii

# Load default options from a TOML file
scrub --config ./scrub.toml < sensitive_prompt.txt
```

Recursive mode processes UTF-8 `.txt`, `.md`, `.csv`, `.json`, `.yaml`,
`.yml`, `.toml`, and `.log` files. It writes only those processed files
under the output directory, preserving their relative paths; other files
are skipped. The output directory must be outside the input directory.

Config files use TOML. Command-line flags can enable additional options:

```toml
scrub_pii = true
keep_homoglyphs = false
keep_url_trackers = false
quiet = false
```

Pass `--config <PATH>` to load a file. All fields are optional and default
to `false`; unknown fields are rejected.

Clipboard support is optional and is not included in the prebuilt binaries.
Build with `--features clip` to enable it. It requires a graphical desktop
session with a supported system clipboard; headless servers and CI cannot
use `--clip`. Clipboard backend requirements can vary by operating system
and Linux desktop environment.

Every run prints a one-line-per-finding summary to **stderr** (so it never
pollutes stdout when you're piping into another tool):

```
$ echo 'check https://x.com?utm_source=x fbclid=y jane@example.com' | scrub --scrub-pii
check https://x.com jane@example.com
scrub: stripped 1 URL tracking parameter(s)
scrub: redacted 1 email match(es)
```

Pass `--quiet` to suppress that summary entirely.

### Flags

| Flag | Effect |
|---|---|
| `--clip` | Read from and write back to the system clipboard instead of stdin/stdout |
| `--config <PATH>` | Load default options from a TOML config file |
| `--recursive <DIR>` | Scrub supported text files under a directory (requires `--out <DIR>`) |
| `--scrub-pii` | Redact emails, API keys/tokens, JWTs, and internal IPv4 addresses |
| `--keep-homoglyphs` | Don't fold lookalike Cyrillic/Greek letters back to ASCII |
| `--keep-url-trackers` | Don't touch query parameters on URLs |
| `--image <PATH>` | Scrub a PNG/JPEG's metadata instead of running text mode |
| `--out <PATH>` | Output path (required with `--image`; optional in text mode) |
| `--quiet` | Suppress the stderr summary |

## What image scrubbing actually strips

No image is decoded or re-encoded — `scrub` parses the container format
directly and drops only the metadata-bearing segments, so pixel data is
untouched byte-for-byte and the operation is sub-millisecond even on
real photos.

- **PNG**: `tEXt`, `zTXt`, `iTXt` (free-text metadata), `eXIf` (embedded
  EXIF), `tIME` (timestamp), `iCCP` (embedded color profile).
- **JPEG**: `APP1` (EXIF/GPS/XMP), `APP2` (usually an embedded ICC
  profile), `APP13` (Photoshop metadata block), `COM` (comments).

## What PII scrubbing catches

Conservative, local regex matching only — no ML model, no network call:

- Email addresses
- JWTs (`eyJ...`.`...`.`...`)
- API keys/tokens for common formats: OpenAI (`sk-`), Anthropic
  (`sk-ant-`), AWS (`AKIA`/`ASIA`), GitHub (`ghp_`/`gho_`/`github_pat_`),
  Slack (`xox*`), Google (`AIza`), GitLab (`glpat-`), npm (`npm_`),
  SendGrid, Stripe.
- Internal/private IPv4 addresses (RFC1918, loopback, link-local)

## Design notes

- **Rust, small dependency tree.** Core build only needs `regex` and
  `clap`. Clipboard support (`arboard`) is feature-gated behind `--features
  clip` so the default binary never needs a display server or GUI libs
  and always builds cleanly in headless CI.
- **No image crate.** Metadata stripping is a direct PNG chunk / JPEG
  marker-segment parser, not a decode-modify-re-encode round trip. This
  keeps output pixel-identical to the source and keeps the binary tiny.
- **URL cleaning is allowlist-aware, not blind.** It only strips a curated
  list of known tracking parameters and special-cases YouTube's `t=`
  (timestamp) so functional query parameters are never touched.

## Tests

```bash
cargo test --release
```

20 unit tests cover invisible-character stripping, homoglyph folding, URL
tracking-parameter removal (including the YouTube-timestamp edge case),
PII redaction for every supported pattern, and PNG/JPEG metadata
stripping verified against real files generated with Pillow/piexif.
