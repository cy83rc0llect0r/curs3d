<div align="center">

<img src="https://raw.githubusercontent.com/amirreza.nazarizadeh/curs3d/main/docs/assets/logo.svg" alt="curs3d logo" width="120">

# curs3d

### What breaks your program when the world isn't nice?

[![crates.io](https://img.shields.io/crates/v/curs3d.svg)](https://crates.io/crates/curs3d)
[![PyPI](https://img.shields.io/pypi/v/curs3d.svg)](https://pypi.org/project/curs3d/)
[![npm](https://img.shields.io/npm/v/curs3d.svg)](https://www.npmjs.com/package/curs3d)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust 1.85+](https://img.shields.io/badge/rust-1.85%2B-orange.svg)](https://www.rust-lang.org)
[![Platform: Linux](https://img.shields.io/badge/platform-linux-lightgrey.svg)](#-limitations)
[![PRs welcome](https://img.shields.io/badge/PRs-welcome-brightgreen.svg)](CONTRIBUTING.md)

**[Why?](#-why)** · **[Features](#-features)** · **[Quick start](#-quick-start)** · **[Install](#-install)** · **[Usage](#-usage)** · **[Plugins](#plugins)** · **[Limitations](#-limitations)** · **[Development](#-development)**

<img src="https://raw.githubusercontent.com/amirreza.nazarizadeh/curs3d/main/docs/assets/demo.svg" alt="curs3d finding a lost update and a half-written file in a todo app" width="760">

</div>

---

## 🤔 Why?

Your tests ask: "does it work when everything goes right?"

curs3d asks: "what does it do to your data when things go wrong?"

You kill a program halfway through writing `tasks.json`. The file is now empty. You never saw it, because the kill window is a few microseconds wide. curs3d hits that window on purpose, many times, and shows you the file.

It runs any command, in any language, inside a **fresh copy of your directory**. Then it breaks the world around it and checks what is left.

## ✨ Features

| | |
|---|---|
| 💀 | **Five built-in curses.** Killed mid-write, hostile file names, closed pipes, no terminal, two copies at once. |
| 🧪 | **Evidence or nothing.** A failure always comes with the file, the hash or the stack trace that proves it. |
| 🔁 | **Reproducible.** Every failure prints a command with the random seed. Run it again, get the same failure. |
| 🗂️ | **Your real files are safe.** Every run happens in a temp copy. `HOME` and `TMPDIR` point inside it. |
| 🌍 | **Any language.** It runs a command and watches files. Python, Go, Bash, Node, Rust, whatever. |
| 🔌 | **Plugins.** Any executable named `curs3d-curse-<name>` is a new curse. Write it in any language. |
| 🤖 | **CI friendly.** `--json` report and clean exit codes. |
| 🚫 | **No root.** No containers, no kernel modules. |

## 🚀 Quick start

```bash
curs3d -- python3 todo.py add "buy milk"
```

The part after `--` is your command. That's it.

Try the broken and the fixed example from this repo:

```bash
cd examples
echo '[]' > tasks.json
curs3d -- python3 todo.py add milk          # FAILS kill and twins
curs3d -- python3 todo_fixed.py add milk    # passes everything
```

`todo.py` truncates the file before it writes it, and it reads and writes with no lock. `todo_fixed.py` writes a temp file, renames it into place and holds a lock.

## 📦 Install

| Method | Command |
|---|---|
| **Cargo** | `cargo install curs3d` |
| **pip / pipx** | `pipx install curs3d` or `pip install curs3d` |
| **npm** | `npm install -g curs3d` |
| **Shell script** | `curl -fsSL https://raw.githubusercontent.com/amirreza.nazarizadeh/curs3d/main/install.sh \| sh` |
| **Debian / Ubuntu** | download the `.deb` from [Releases](https://github.com/amirreza.nazarizadeh/curs3d/releases), see below |
| **From source** | `git clone https://github.com/amirreza.nazarizadeh/curs3d && cd curs3d && cargo install --path .` |

```bash
# .deb (amd64 or arm64)
sudo dpkg -i curs3d_0.1.0_x86_64-unknown-linux-gnu.deb
```

The package is called `curs3d` everywhere, and so is the command.

Prebuilt binaries need glibc 2.35 or newer (Ubuntu 22.04, Debian 12 and later). On an older system, use `cargo install curs3d`.

## 📖 Usage

```
curs3d [options] -- <command> [args...]
```

| Option | Meaning |
|---|---|
| `--curse <NAME>` | Run only this curse. Repeat it for more. Plugins must be enabled this way. |
| `--trials <N>` | How many times the `kill` curse tries. Default `50`. |
| `--timeout <SECS>` | Time limit for each run. Default `30`. |
| `--seed <N>` | Fix the random seed to replay a run. |
| `--json` | Print a JSON report instead of the table. |
| `--color <WHEN>` | `always`, `never` or `auto`. |
| `curs3d list` | Show built-in curses and the plugins found on `PATH`. |

### What happens on every run

1. The current directory is copied to a temp dir. **Your real directory is never touched.**
2. The command runs once with no curse. This is the **baseline**. If it fails, curs3d stops. There is nothing to compare against.
3. Each curse runs on its own fresh copy. The result is compared to the baseline, using SHA-256 hashes of every file.

### The curses

| Curse | What it does | Fails when |
|---|---|---|
| `kill` | Sends `SIGKILL` and `SIGINT` while the command writes. It watches the files with inotify and also tries random delays. | A file is empty, cut short or no longer parses (JSON, TOML, YAML), or temp files are left behind. |
| `names` | Runs in a path with spaces and Persian characters. Renames file arguments to hostile names: spaces, a leading dash, unicode. | The command crashes where the baseline worked. |
| `pipe` | Closes stdout early, like `curs3d … \| head`. | The command panics or prints a traceback. |
| `no-tty` | No terminal, stdin closed, minimal environment. Like cron. | The command hangs past `--timeout`. |
| `twins` | Starts two copies at the same instant in the same directory. | A file is corrupted, or an update is lost compared to two runs in a row. |

A curse that does not apply is **skipped**, never passed. For example `kill` skips a command that writes no files.

### Reading the output

| Status | Meaning |
|---|---|
| `pass` | The command survived this curse. |
| `FAIL` | It broke. The `evidence:` lines say how. The `reproduce:` line replays it. |
| `skipped` | The curse does not apply to this command. |

The summary shows how many curses survived. The exit code tells CI:

| Code | Meaning |
|---|---|
| `0` | Every curse passed or was skipped. |
| `1` | At least one curse failed. |
| `2` | curs3d itself failed: the baseline broke, a plugin is broken, bad arguments. |

### In CI

```bash
curs3d --json --seed 42 -- ./my-tool sync > curs3d-report.json
```

The JSON has `summary.passed`, `summary.failed`, `summary.survival_score` and, for each curse, `status`, `evidence` and `reproduce`.

### Plugins

A plugin is any executable named `curs3d-curse-<name>` on your `PATH`. It talks JSON: one call to describe itself, one to run.

```bash
curs3d list                                  # built-in curses and plugins found
curs3d --curse tz -- python3 report.py       # run a plugin
```

curs3d never runs a plugin unless you enable it with `--curse`, because a plugin is arbitrary code. The full protocol is in [docs/plugins.md](docs/plugins.md). There is a complete Python example in [`examples/plugins/curs3d-curse-tz`](examples/plugins/curs3d-curse-tz), which runs your command with `TZ=Pacific/Kiritimati` (UTC+14).

## ⚠️ Limitations

- **Not a security sandbox.** It copies files in the current directory, nothing else. Absolute paths, the network and databases still reach the real world. Only run commands you trust and that are safe to repeat.
- **Linux only.** It uses inotify, process groups and `/proc`. macOS and Windows are not supported.
- **Directory copy.** A big directory is copied on every run. The `kill` curse takes about `trials × baseline time`.
- **`twins` compares against two runs in a row.** A command whose output differs every time, like one that writes a timestamp, can look different without losing an update. Check the hashes in the evidence before you trust a `twins` failure.
- **Byte-identical rewrites.** A program that rewrites a file with the same bytes can slip past the `kill` diff. The "does it still parse" check still applies.

## 🛠️ Development

```bash
cargo test                                   # needs python3 on PATH
cargo clippy --all-targets -- -D warnings
```

Each curse is a module in `src/curse/` behind one trait:

```rust
pub trait Curse {
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn run(&self, ctx: &CurseCtx<'_>) -> Result<Outcome>;
}
```

Return `Outcome::pass()`, `Outcome::skipped("why")` or `Outcome::fail(evidence, reproduce_command)`. Register your curse in `builtin_curses()` in `src/curse/mod.rs` and add a failing and a passing test. More in [CONTRIBUTING.md](CONTRIBUTING.md).

Security issues: see [SECURITY.md](SECURITY.md). Changes: see [CHANGELOG.md](CHANGELOG.md).

## 📄 License

MIT. See [LICENSE](LICENSE).
