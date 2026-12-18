# Contributing to curs3d

Thanks for helping. The most useful contributions are new curses, and bug
reports that include the seed and the reproduce command curs3d printed.

## Setup

```bash
git clone https://github.com/cy83rc0llect0r/curs3d
cd curs3d
cargo test
```

Before you open a pull request, run:

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test
```

curs3d is Linux-only (it uses inotify, `/proc` and process groups). Tests
need `python3` on `PATH`.

## Add a built-in curse

1. Create `src/curse/<name>.rs` and implement the `Curse` trait
   (`name`, `description`, `run`).
2. Register it in `builtin_curses()` in `src/curse/mod.rs`.
3. Add one failing and one passing test in `tests/integration.rs`.
4. Add a row to the curses table in `README.md`.

Rules for a curse:

- **No evidence, no failure.** A `fail` outcome must carry evidence and a
  reproduce command.
- Return `skipped` when the curse does not apply, never `pass`.
- Never touch the real directory. Use the sandbox's fresh copy.
- No root, no network, no global state.

## Write a plugin instead

If the curse is niche or needs another language, ship it as a plugin:
an executable named `curs3d-curse-<name>`. The protocol is in
[docs/plugins.md](docs/plugins.md) and there is a working example in
[`examples/plugins/curs3d-curse-tz`](examples/plugins/curs3d-curse-tz).

## Pull requests

- Keep them small and focused. Explain *what breaks* without your change.
- Update `CHANGELOG.md` under `Unreleased`.
- By contributing you agree that your work is licensed under the MIT
  license.

## Releasing (maintainers)

1. Bump the version in `Cargo.toml`, `pyproject.toml` and `npm/package.json`
   (they must match; the release workflow checks this).
2. Update `CHANGELOG.md`, commit, push, and wait for CI to be green.
3. Tag and push. Use a pre-release tag first (`v0.1.1-rc1`) to test the
   build; it only creates a GitHub pre-release.

   ```bash
   git tag v0.1.1 && git push origin v0.1.1
   ```

   The Release workflow attaches the tarballs, checksums and `.deb` files to
   the GitHub Release. It needs no secrets.
4. PyPI publishes by itself: the `PyPI` workflow runs on the same tag and
   uses trusted publishing (no secret). Run it by hand from the Actions tab
   (`workflow_dispatch`) to test the build without publishing.
5. crates.io and npm are published from your own machine:

   ```bash
   cargo publish                                      # after `cargo login`
   cp README.md LICENSE npm/ && cd npm && npm publish --access public
   ```

   Publish npm last: its installer downloads the binary from the GitHub
   Release.
