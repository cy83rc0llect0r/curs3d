//! Plugin curses: external executables named `curs3d-curse-<name>` found on
//! PATH, written in any language. See docs/plugins.md for the protocol.
//!
//! Plugins are arbitrary code: they run only when the user explicitly enables
//! them with `--curse <name>`. curs3d prepares the fresh copy and the baseline
//! JSON, enforces --timeout, and reports an error if the plugin's JSON is
//! invalid.

use crate::curse::{CurseCtx, Outcome, Status};
use crate::runner::Baseline;
use crate::snapshot::Snapshot;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub const PROTOCOL_VERSION: u32 = 1;

pub struct Plugin {
    pub name: String,
    pub path: PathBuf,
}

#[derive(Debug, Deserialize)]
pub struct PluginInfo {
    pub name: String,
    pub description: String,
    pub protocol_version: u32,
}

#[derive(Debug, Deserialize)]
struct PluginOutcome {
    status: Status,
    #[serde(default)]
    evidence: Vec<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    reproduce: Option<String>,
}

/// What we hand to a plugin as the baseline, as JSON on disk.
#[derive(Serialize)]
struct BaselineJson<'a> {
    exit_code: Option<i32>,
    duration_ms: u128,
    before: &'a Snapshot,
    after: &'a Snapshot,
    /// Files the baseline run created or modified (the interesting targets).
    written_files: Vec<String>,
}

impl Plugin {
    /// Discover every executable `curs3d-curse-<name>` on PATH, deduplicated
    /// by name (first PATH hit wins, like a shell).
    pub fn discover() -> Vec<Plugin> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut seen: Vec<String> = Vec::new();
        let mut plugins = Vec::new();
        for dir in std::env::split_paths(&path) {
            let entries = match std::fs::read_dir(&dir) {
                Ok(e) => e,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let Some(rest) = name.strip_prefix("curs3d-curse-") else {
                    continue;
                };
                if rest.is_empty() {
                    continue;
                }
                if seen.iter().any(|s| s == rest) {
                    continue;
                }
                let is_exec = entry
                    .metadata()
                    .map(|m| m.permissions().mode() & 0o111 != 0)
                    .unwrap_or(false);
                if !is_exec {
                    continue;
                }
                seen.push(rest.to_string());
                plugins.push(Plugin {
                    name: rest.to_string(),
                    path: entry.path(),
                });
            }
        }
        plugins
    }

    /// Run `curs3d-curse-<name> info` and validate the protocol version.
    pub fn info(&self) -> Result<PluginInfo> {
        let out = Command::new(&self.path)
            .arg("info")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .with_context(|| format!("running '{} info'", self.path.display()))?;
        if !out.status.success() {
            bail!(
                "'{} info' exited with {:?}: {}",
                self.path.display(),
                out.status.code(),
                String::from_utf8_lossy(&out.stderr).trim_end()
            );
        }
        let info: PluginInfo = serde_json::from_slice(&out.stdout)
            .with_context(|| format!("invalid JSON from '{} info'", self.path.display()))?;
        if info.protocol_version != PROTOCOL_VERSION {
            bail!(
                "plugin '{}' speaks protocol version {} (curs3d supports {})",
                info.name,
                info.protocol_version,
                PROTOCOL_VERSION
            );
        }
        Ok(info)
    }

    /// Run the command under this curse and parse the plugin's verdict.
    /// curs3d prepares the copy and baseline, and enforces the timeout.
    pub fn run(&self, ctx: &CurseCtx<'_>, baseline: &Baseline) -> Result<Outcome> {
        let copy = ctx.sandbox.fresh_copy()?;
        let baseline_dir = write_baseline(baseline)?;
        let baseline_json = baseline_dir.path().join("baseline.json");

        let mut child = Command::new(&self.path)
            .arg("run")
            .arg("--dir")
            .arg(&copy.dir)
            .arg("--baseline")
            .arg(&baseline_json)
            .arg("--timeout")
            .arg(ctx.cfg.timeout_secs.to_string())
            .arg("--")
            .args(&ctx.cfg.command)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("spawning '{} run'", self.path.display()))?;
        let (stdout, stderr) = crate::proc::take_streams(&mut child);
        let (exit_code, timed_out, _) =
            crate::proc::wait_with_timeout(&mut child, ctx.cfg.timeout_secs);
        let stdout = stdout.join().unwrap_or_default();
        let stderr = stderr.join().unwrap_or_default();

        if timed_out {
            bail!(
                "plugin '{}' exceeded the {}s timeout and was killed",
                self.name,
                ctx.cfg.timeout_secs
            );
        }
        if exit_code != Some(0) {
            bail!(
                "plugin '{}' exited with code {:?}: {}",
                self.name,
                exit_code,
                crate::runner::truncate_str(String::from_utf8_lossy(&stderr).trim_end(), 400)
            );
        }

        let outcome: PluginOutcome = serde_json::from_slice(&stdout).with_context(|| {
            format!(
                "invalid JSON from '{}' (expected a status/evidence object on stdout): {}",
                self.name,
                crate::runner::truncate_str(String::from_utf8_lossy(&stdout).trim_end(), 300)
            )
        })?;

        // Never report a failure without evidence.
        if outcome.status == Status::Fail && outcome.evidence.is_empty() {
            bail!(
                "plugin '{}' reported a failure with no evidence — refusing to report it",
                self.name
            );
        }
        Ok(Outcome {
            status: outcome.status,
            evidence: outcome.evidence,
            note: outcome.note,
            reproduce: outcome.reproduce,
        })
    }
}

fn write_baseline(baseline: &Baseline) -> Result<tempfile::TempDir> {
    let dir = tempfile::Builder::new()
        .prefix("curs3d-baseline-")
        .tempdir()
        .context("creating baseline dir")?;
    let json = BaselineJson {
        exit_code: baseline.exit_code,
        duration_ms: baseline.duration_ms,
        before: &baseline.before,
        after: &baseline.after,
        written_files: baseline.written_files(),
    };
    let path = dir.path().join("baseline.json");
    std::fs::write(&path, serde_json::to_vec_pretty(&json)?)?;
    // The TempDir is returned to the caller: it lives as long as the run.
    Ok(dir)
}
