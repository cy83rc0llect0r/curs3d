pub mod kill;
pub mod names;
pub mod no_tty;
pub mod pipe;
pub mod twins;

use crate::config::Config;
use crate::runner::Baseline;
use crate::sandbox::Sandbox;
use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pass,
    Fail,
    Skipped,
}

/// What one curse came back with. Never report a failure without evidence.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Outcome {
    pub status: Status,
    /// Human-readable evidence lines; required for Fail.
    pub evidence: Vec<String>,
    /// Exact command to reproduce this result (includes the seed).
    pub reproduce: Option<String>,
    /// Optional non-failing remark (why skipped, oddities, ...).
    pub note: Option<String>,
}

impl Outcome {
    pub fn pass() -> Outcome {
        Outcome {
            status: Status::Pass,
            evidence: vec![],
            reproduce: None,
            note: None,
        }
    }
    pub fn skipped(note: impl Into<String>) -> Outcome {
        Outcome {
            status: Status::Skipped,
            evidence: vec![],
            reproduce: None,
            note: Some(note.into()),
        }
    }
    pub fn fail(evidence: Vec<String>, reproduce: impl Into<String>) -> Outcome {
        Outcome {
            status: Status::Fail,
            evidence,
            reproduce: Some(reproduce.into()),
            note: None,
        }
    }
}

/// A named curse result row for the report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurseResult {
    pub name: String,
    pub description: String,
    pub outcome: Outcome,
}

/// Everything a curse needs: config, the sandbox that makes fresh copies,
/// and the recorded baseline run to compare against.
pub struct CurseCtx<'a> {
    pub cfg: &'a Config,
    pub sandbox: &'a Sandbox,
    pub baseline: &'a Baseline,
}

pub trait Curse {
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn run(&self, ctx: &CurseCtx<'_>) -> Result<Outcome>;
}

/// All built-in curses, in report order.
pub fn builtin_curses() -> Vec<Box<dyn Curse>> {
    vec![
        Box::new(kill::KillCurse),
        Box::new(names::NamesCurse),
        Box::new(pipe::PipeCurse),
        Box::new(no_tty::NoTtyCurse),
        Box::new(twins::TwinsCurse),
    ]
}
