use crate::cli::Opts;
use anyhow::Result;
use rand::rngs::StdRng;
use rand::SeedableRng;

/// Which curses to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    /// Default: all built-in curses (plugins stay off unless named).
    BuiltIns,
    /// Explicit list of names (built-in or plugin).
    Named(Vec<String>),
}

#[derive(Debug)]
pub struct Config {
    pub command: Vec<String>,
    pub trials: u32,
    pub timeout_secs: u64,
    pub seed: u64,
    pub json: bool,
    pub color: bool,
    pub selection: Selection,
}

impl Config {
    pub fn from_opts(opts: &Opts) -> Result<Self> {
        if opts.command.is_empty() {
            anyhow::bail!("no command given; usage: curs3d [options] -- <command> [args...]");
        }
        let color = match opts.color {
            crate::cli::ColorChoice::Always => true,
            crate::cli::ColorChoice::Never => false,
            // Auto: color only when stdout is a terminal.
            crate::cli::ColorChoice::Auto => atty_stdout(),
        };
        let selection = if opts.curses.is_empty() {
            Selection::BuiltIns
        } else {
            Selection::Named(opts.curses.clone())
        };
        Ok(Config {
            command: opts.command.clone(),
            trials: opts.trials,
            timeout_secs: opts.timeout,
            seed: opts.seed.unwrap_or_else(random_seed),
            json: opts.json,
            color,
            selection,
        })
    }

    pub fn rng(&self) -> StdRng {
        StdRng::seed_from_u64(self.seed)
    }
}

fn atty_stdout() -> bool {
    unsafe { libc::isatty(libc::STDOUT_FILENO) == 1 }
}

fn random_seed() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    t.as_nanos() as u64 ^ ((std::process::id() as u64) << 32)
}
