# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project
uses [Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-12-18

First release.

### Added
- Five built-in curses: `kill`, `names`, `pipe`, `no-tty`, `twins`.
- Fresh copy of the working directory for every run; `HOME` and `TMPDIR`
  point inside it.
- Baseline run, with file-tree SHA-256 snapshots before and after.
- Colored terminal report with evidence and a reproduce command (with the
  random seed) for every failure; `--json` report for CI.
- Exit codes: `0` all pass, `1` a curse failed, `2` curs3d itself errored.
- Plugin protocol: any executable named `curs3d-curse-<name>` on `PATH`,
  enabled explicitly with `--curse <name>`. Example plugin: `tz`.
- Packaging: crates.io, PyPI (wheel), npm, `.deb`, release tarballs and an
  `install.sh` script.

[0.1.0]: https://github.com/amirreza.nazarizadeh/curs3d/releases/tag/v0.1.0
