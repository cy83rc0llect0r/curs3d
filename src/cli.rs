use clap::{ArgAction, Parser, Subcommand, ValueEnum};

/// Parse command-line options. Exits the process on bad args (clap default).
pub fn parse() -> Opts {
    Opts::parse()
}

pub const SAFETY: &str = "NOT a security sandbox: absolute paths, network calls and \
databases still reach the real world. Only run commands you trust and that are safe to repeat.";

#[derive(Copy, Clone, PartialEq, Eq, Debug, ValueEnum)]
pub enum ColorChoice {
    Always,
    Never,
    Auto,
}

#[derive(Parser)]
#[command(
    name = "curs3d",
    version,
    about = "Run any command under hostile but realistic conditions and report what broke.",
    long_about = format!(
        "Run any command under hostile but realistic conditions and report what broke.\n\n\
         Usage: curs3d [options] -- <command> [args...]\n\n\
         Every run happens in a fresh copy of the current directory; the real directory\n\
         is never touched. If the baseline run fails, no curses are run.\n\n\
         WARNING: {SAFETY}"
    ),
    arg_required_else_help = true,
    subcommand_negates_reqs = true
)]
pub struct Opts {
    /// List built-in curses and discovered plugins, then exit.
    #[command(subcommand)]
    pub subcommand: Option<Sub>,

    /// Run only these curses (repeatable). Built-in: kill, names, pipe, no-tty, twins.
    /// Plugins (executables named curs3d-curse-<name> on PATH) must be enabled explicitly.
    #[arg(long = "curse", value_name = "NAME", action = ArgAction::Append)]
    pub curses: Vec<String>,

    /// Number of trials for the kill curse.
    #[arg(long, default_value_t = 50)]
    pub trials: u32,

    /// Per-run timeout in seconds.
    #[arg(long, default_value_t = 30)]
    pub timeout: u64,

    /// Random seed for reproducible runs (default: random).
    #[arg(long)]
    pub seed: Option<u64>,

    /// Print a machine-readable JSON report for CI instead of the colored table.
    #[arg(long)]
    pub json: bool,

    /// Whether to color the report.
    #[arg(long, value_enum, default_value_t = ColorChoice::Auto)]
    pub color: ColorChoice,

    /// The command to test, after --. It is run inside a fresh copy of the
    /// current directory, never in the real directory.
    #[arg(trailing_var_arg = true, required = true, allow_hyphen_values = true)]
    pub command: Vec<String>,
}

#[derive(Subcommand)]
pub enum Sub {
    /// List built-in curses and discovered plugins (curs3d-curse-<name> on PATH).
    List,
}
