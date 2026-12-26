# Security Policy

`scrub` handles data that may contain private information. Please do not
include real secrets, personal information, or unredacted private files in
public bug reports.

## Reporting a vulnerability

For a vulnerability that could expose data, bypass scrubbing, or compromise
users, email **amant.codes@gmail.com** with a concise description and
reproduction steps. Please allow time for a fix before disclosing the issue
publicly. For non-sensitive bugs, use the GitHub issue tracker.

`scrub` processes input locally and does not intentionally make network
requests. Its output is a best-effort scrub, not a guarantee that all
sensitive content has been removed. Review output before sharing it.
