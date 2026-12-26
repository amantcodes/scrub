# Changelog

All notable changes to `scrub` are documented here.

## [0.3.0] - 2026-12-26

- Added a prebuilt Linux aarch64 binary and SHA-256 checksums to releases.
- Added a crates.io publish workflow for the `scrub-local` package.
- Improved the README quick start and installation guidance.
- Renamed the Cargo package to `scrub-local` because `scrub` and `scrub-cli` are already registered on crates.io; the installed binary remains `scrub`.

## [0.2.0] - 2026-12-26

- Added recursive processing for supported UTF-8 text files.
- Added optional TOML configuration files.
- Added prebuilt binary downloads for Linux, macOS, and Windows through GitHub Releases.
- Documented clipboard platform requirements.

## [0.1.0] - 2026-12-26

- Initial release of local text, URL, PII, and image metadata scrubbing.
- Added optional clipboard support through the `clip` feature.
