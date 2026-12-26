# Contributing

Thanks for helping improve `scrub`.

## Development

1. Install Rust 1.74 or newer.
2. Make your change on a branch.
3. Run `cargo fmt --check` and `cargo test` from this directory.
4. Open a pull request with a clear description and any relevant examples.

Keep the default build usable in headless environments. Clipboard support should remain behind the `clip` feature, and scrubbing must stay local with no network calls.

## Publishing

The Cargo package is named `scrub-local` because `scrub` and `scrub-cli` are already registered on crates.io. To publish, add a crates.io API token as the GitHub Actions repository secret `CRATES_IO_TOKEN`, then run the **Publish to crates.io** workflow from the Actions tab. The published package installs the `scrub` executable.

## Reporting bugs

Include your operating system, Rust version, command used, and a minimal example. Remove secrets and personal data before sharing input or output.
