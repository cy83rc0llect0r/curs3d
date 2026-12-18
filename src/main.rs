mod check;
mod cli;
mod config;
mod curse;
mod inotify;
mod plugin;
mod proc;
mod report;
mod runner;
mod sandbox;
mod snapshot;

use crate::curse::Status;
use anyhow::Result;
use std::process::ExitCode;

fn main() -> ExitCode {
    // Rust ignores SIGPIPE by default, which makes `println!` panic when the
    // reader goes away (`curs3d list | head`). Behave like a normal CLI tool.
    // SAFETY: signal() with SIG_DFL is async-signal-safe and runs before any
    // thread is started.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("curs3d: error: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<ExitCode> {
    let opts = cli::parse();

    if let Some(cli::Sub::List) = opts.subcommand {
        list_curses();
        return Ok(ExitCode::SUCCESS);
    }

    let cfg = config::Config::from_opts(&opts)?;

    // Never run anything in the real directory: every run gets a fresh copy.
    let sandbox = sandbox::Sandbox::new(&cfg)?;
    let runner = runner::Runner::new(cfg, sandbox);

    // 1. Baseline run with no curse. If it fails, stop and say so.
    let baseline = match runner.baseline()? {
        Some(b) => b,
        None => return Ok(ExitCode::from(2)),
    };

    // 2. Run each enabled curse on a fresh copy and compare with the baseline.
    let results = runner.run_curses(&baseline)?;
    report::render(
        &results,
        &baseline,
        &runner.cfg.command,
        runner.cfg.seed,
        runner.cfg.json,
        runner.cfg.color,
    );

    if results.iter().any(|r| r.outcome.status == Status::Fail) {
        Ok(ExitCode::from(1))
    } else {
        Ok(ExitCode::SUCCESS)
    }
}

/// `curs3d list`: built-in curses, then discovered plugins. Plugin `info` is
/// only executed here for listing purposes; a plugin's `run` happens only
/// when the user explicitly names it with --curse.
fn list_curses() {
    println!("built-in curses:");
    for c in curse::builtin_curses() {
        println!("  {:<8} {}", c.name(), c.description());
    }
    println!("\nplugins (executables named curs3d-curse-<name> on PATH):");
    let plugins = plugin::Plugin::discover();
    if plugins.is_empty() {
        println!("  (none found)");
    }
    for p in &plugins {
        match p.info() {
            Ok(info) => println!("  {:<8} {} [plugin]", p.name, info.description),
            Err(e) => println!("  {:<8} (broken plugin: {e})", p.name),
        }
    }
    println!("\nplugins run only when enabled explicitly: curs3d --curse <name> -- <command>");
}
