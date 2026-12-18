//! The twins curse: start two copies of the command at the same time in the
//! same directory. Fails on corrupted files or lost updates.
//!
//! Detection: curs3d first runs the command twice *sequentially* in one copy
//! (the reference: both updates applied in order). Then it runs two copies
//! concurrently in a shared copy. If both twins exit 0 but the files the
//! baseline writes end up different from the sequential reference, an update
//! was lost or a file was corrupted mid-race.

use crate::check;
use crate::curse::{Curse, CurseCtx, Outcome, Status};
use crate::proc;
use crate::snapshot::Snapshot;
use anyhow::Result;
use std::time::{Duration, Instant};

pub struct TwinsCurse;

impl Curse for TwinsCurse {
    fn name(&self) -> &'static str {
        "twins"
    }

    fn description(&self) -> &'static str {
        "two copies at once in the same directory; fails on corrupted files or lost updates"
    }

    fn run(&self, ctx: &CurseCtx<'_>) -> Result<Outcome> {
        let targets = ctx.baseline.written_files();
        if targets.is_empty() {
            return Ok(Outcome::skipped(
                "the baseline run does not write any files, so two copies cannot corrupt each other",
            ));
        }

        // Reference: run the command twice sequentially in one copy.
        let seq_copy = ctx.sandbox.fresh_copy()?;
        let run1 = proc::run_capture(&ctx.cfg.command, &seq_copy, &[], ctx.cfg.timeout_secs)?;
        let run2 = proc::run_capture(&ctx.cfg.command, &seq_copy, &[], ctx.cfg.timeout_secs)?;
        if !run1.succeeded() || !run2.succeeded() {
            return Ok(Outcome::skipped(
                "the command does not succeed when run twice sequentially, so there is no \
                 no-lost-update reference to compare against",
            ));
        }
        let seq_snap = Snapshot::take(&seq_copy.dir)?;

        // Twins: two concurrent copies in one shared directory.
        let twin_copy = ctx.sandbox.fresh_copy()?;
        let mut twin_a = proc::spawn(&ctx.cfg.command, &twin_copy, &[], proc::Io::Capture)?;
        let mut twin_b = proc::spawn(&ctx.cfg.command, &twin_copy, &[], proc::Io::Capture)?;
        let drain_a = proc::take_streams(&mut twin_a);
        let drain_b = proc::take_streams(&mut twin_b);

        let deadline = Instant::now() + Duration::from_secs(ctx.cfg.timeout_secs.max(1));
        let mut hung = false;
        loop {
            let a_done = matches!(twin_a.try_wait(), Ok(Some(_)));
            let b_done = matches!(twin_b.try_wait(), Ok(Some(_)));
            if a_done && b_done {
                break;
            }
            if Instant::now() >= deadline {
                hung = true;
                proc::kill_group(&mut twin_a);
                proc::kill_group(&mut twin_b);
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let code_a = twin_a.wait().ok().and_then(|s| s.code());
        let code_b = twin_b.wait().ok().and_then(|s| s.code());
        let (out_a, err_a) = (
            drain_a.0.join().unwrap_or_default(),
            drain_a.1.join().unwrap_or_default(),
        );
        let (out_b, err_b) = (
            drain_b.0.join().unwrap_or_default(),
            drain_b.1.join().unwrap_or_default(),
        );
        let stderr_a = err_a;
        let stderr_b = err_b;
        let _ = (out_a, out_b);

        if hung {
            return Ok(Outcome::fail(
                vec![
                    "two concurrent copies hung past the timeout (possible deadlock over the \
                     shared files)"
                        .into(),
                ],
                reproduce_line(ctx),
            ));
        }

        let twin_snap = Snapshot::take(&twin_copy.dir)?;
        let both_ok = code_a == Some(0) && code_b == Some(0);
        let mut evidence: Vec<String> = Vec::new();

        // 1. Corruption: empty/truncated/unparseable files (shared logic
        //    with the kill curse). Temp-file litter only if both exited 0.
        for f in check::check_corruption(&twin_snap, ctx.baseline, both_ok) {
            evidence.push(format!("{} — {}", f.file, f.problem));
        }

        // 2. Lost updates: both twins succeeded, but the files differ from
        //    the sequential double-run reference.
        if both_ok {
            for target in &targets {
                let twin_state = twin_snap.files.get(target);
                let seq_state = seq_snap.files.get(target);
                if twin_state != seq_state {
                    evidence.push(format!(
                        "{} — lost update: after two concurrent runs it is {} but after two \
                         sequential runs it is {}",
                        target,
                        describe(twin_state),
                        describe(seq_state),
                    ));
                }
            }
        } else if evidence.is_empty() {
            // A twin crashed but the files survived: not a corruption failure
            // per spec, but worth surfacing.
            return Ok(Outcome {
                status: Status::Pass,
                evidence: vec![],
                reproduce: None,
                note: Some(format!(
                    "one twin exited with code {:?} (the other: {:?}); files stayed intact, \
                     so this is not counted as corruption",
                    code_a, code_b
                )),
            });
        }

        if evidence.is_empty() {
            return Ok(Outcome::pass());
        }
        let mut full = vec![format!(
            "two concurrent runs (exit codes {:?} and {:?}) left the shared files in a worse \
             state than two sequential runs",
            code_a, code_b
        )];
        full.extend(evidence);
        if !stderr_a.is_empty() || !stderr_b.is_empty() {
            full.push(format!(
                "stderr (twin A): {}\nstderr (twin B): {}",
                crate::runner::truncate_str(String::from_utf8_lossy(&stderr_a).trim_end(), 300),
                crate::runner::truncate_str(String::from_utf8_lossy(&stderr_b).trim_end(), 300),
            ));
        }
        Ok(Outcome::fail(full, reproduce_line(ctx)))
    }
}

fn describe(state: Option<&crate::snapshot::FileState>) -> String {
    match state {
        Some(s) => format!(
            "{} bytes (sha256 {}…)",
            s.size,
            &s.hash[..8.min(s.hash.len())]
        ),
        None => "missing".to_string(),
    }
}

fn reproduce_line(ctx: &CurseCtx<'_>) -> String {
    format!(
        "curs3d --seed {} --curse twins -- {}  (two copies started at the same instant)",
        ctx.cfg.seed,
        ctx.cfg.command.join(" ")
    )
}
