//! The names curse: run inside a path containing spaces and Persian
//! characters, and rename file arguments to hostile names (spaces, leading
//! dash, unicode). Fails if the command then crashes or misbehaves compared
//! to the baseline.

use crate::curse::{Curse, CurseCtx, Outcome};
use crate::proc;
use crate::runner::truncate_str;
use anyhow::Result;
use rand::Rng;
use std::path::Path;

pub struct NamesCurse;

/// The hostile directory the run lives in: Persian text and spaces.
const HOSTILE_DIR: &str = "کار directory با فاصله";

/// Hostile replacements for file arguments. Extensions are kept so programs
/// that dispatch on extension still see the right kind of file.
const HOSTILE_STEMS: &[&str] = &[
    "داده بد",          // Persian, with a space
    "-leading dash",    // looks like a flag
    "file with spaces", // plain spaces
    "فایل-بد",          // Persian with a dash inside
];

impl Curse for NamesCurse {
    fn name(&self) -> &'static str {
        "names"
    }

    fn description(&self) -> &'static str {
        "runs in a path with spaces/Persian chars and renames file args to hostile names"
    }

    fn run(&self, ctx: &CurseCtx<'_>) -> Result<Outcome> {
        let mut rng = ctx.cfg.rng();

        // Variant A: hostile working directory only.
        let copy = ctx.sandbox.fresh_copy_in(HOSTILE_DIR)?;
        let out = proc::run_capture(&ctx.cfg.command, &copy, &[], ctx.cfg.timeout_secs)?;
        if let Some(evidence) = failure_evidence(&out, ctx, "hostile directory", &copy.dir, &[]) {
            return Ok(Outcome::fail(vec![evidence], reproduce_line(ctx)));
        }

        // Variant B: hostile directory + file arguments renamed to hostile names.
        let file_args = find_file_args(&copy.dir, &ctx.cfg.command);
        if file_args.is_empty() {
            // Nothing to rename; the hostile-directory variant already ran.
            return Ok(Outcome::pass());
        }
        let copy = ctx.sandbox.fresh_copy_in(HOSTILE_DIR)?;
        let hostile_names = rename_file_args(&copy.dir, &file_args, &mut rng);
        let argv = rewrite_argv(&ctx.cfg.command, &file_args, &hostile_names);
        let out = proc::run_capture(&argv, &copy, &[], ctx.cfg.timeout_secs)?;
        if let Some(evidence) = failure_evidence(
            &out,
            ctx,
            "hostile directory + renamed arguments",
            &copy.dir,
            &hostile_names,
        ) {
            return Ok(Outcome::fail(vec![evidence], reproduce_line(ctx)));
        }

        Ok(Outcome::pass())
    }
}

/// Indices of argv entries that point at files in the copy (skipping the
/// program itself), paired with the relative path they name.
fn find_file_args(dir: &Path, command: &[String]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (i, arg) in command.iter().enumerate().skip(1) {
        if arg.starts_with('-') || arg.contains('/') && arg.starts_with('/') {
            // Flags and absolute paths are left alone.
            continue;
        }
        let path = dir.join(arg);
        if path.is_file() {
            out.push((i, arg.clone()));
        }
    }
    out
}

/// Rename each file argument to a hostile name. Returns the new names in the
/// same order as the inputs.
fn rename_file_args(dir: &Path, file_args: &[(usize, String)], rng: &mut impl Rng) -> Vec<String> {
    let mut new_names = Vec::new();
    for (_, rel) in file_args {
        let path = dir.join(rel);
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        let hostile = HOSTILE_STEMS[rng.gen_range(0..HOSTILE_STEMS.len())];
        let new_name = format!("{hostile} {stem}{ext}");
        let new_path = dir.join(&new_name);
        if std::fs::rename(&path, &new_path).is_ok() {
            new_names.push(new_name);
        } else {
            // Could not rename (vanished, ...): keep the old name.
            new_names.push(rel.clone());
        }
    }
    new_names
}

fn rewrite_argv(
    command: &[String],
    file_args: &[(usize, String)],
    new_names: &[String],
) -> Vec<String> {
    let mut argv = command.to_vec();
    for ((i, _), new) in file_args.iter().zip(new_names) {
        argv[*i] = new.clone();
    }
    argv
}

fn failure_evidence(
    out: &proc::RunOutput,
    ctx: &CurseCtx<'_>,
    variant: &str,
    dir: &Path,
    hostile_names: &[String],
) -> Option<String> {
    let baseline_ok = ctx.baseline.exit_code == Some(0);
    let failed = out.timed_out || (baseline_ok && out.exit_code != Some(0));
    if !failed {
        return None;
    }
    let mut evidence = format!(
        "under {variant}, the command {} (exit code {:?}; baseline exits 0)",
        if out.timed_out {
            "hung until the timeout"
        } else {
            "failed"
        },
        out.exit_code,
    );
    evidence.push_str(&format!("\n  working dir: {}", dir.display()));
    if !hostile_names.is_empty() {
        evidence.push_str(&format!(
            "\n  hostile argument names: {}",
            hostile_names.join(", ")
        ));
    }
    if !out.stderr.is_empty() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        evidence.push_str(&format!(
            "\n  stderr: {}",
            truncate_str(stderr.trim_end(), 400)
        ));
    }
    Some(evidence)
}

fn reproduce_line(ctx: &CurseCtx<'_>) -> String {
    format!(
        "curs3d --seed {} --curse names -- {}",
        ctx.cfg.seed,
        ctx.cfg.command.join(" ")
    )
}
