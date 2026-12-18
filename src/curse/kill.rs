//! The kill curse: SIGKILL and SIGINT the command while it is writing, many
//! trials, and check that files never end up empty, truncated or unparseable.
//!
//! Timing strategies, mixed across trials:
//! - notify-stop: watch the copy with inotify; the moment a file is opened for
//!   writing (verified via /proc/<pid>/fdinfo) or modified, SIGSTOP the whole
//!   process group, hold a tiny random moment, then kill.
//! - random-delay: kill after a uniformly random delay within the baseline
//!   run's duration.

use crate::check;
use crate::curse::{Curse, CurseCtx, Outcome};
use crate::inotify::{mask, Watcher};
use crate::proc;
use crate::snapshot::Snapshot;
use anyhow::Result;
use rand::Rng;
use std::path::Path;
use std::time::{Duration, Instant};

pub struct KillCurse;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sig {
    Kill,
    Int,
}

impl Sig {
    fn as_i32(self) -> i32 {
        match self {
            Sig::Kill => libc::SIGKILL,
            Sig::Int => libc::SIGINT,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Sig::Kill => "SIGKILL",
            Sig::Int => "SIGINT",
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Strategy {
    /// Stop the process the instant it opens a file for writing or modifies
    /// one, hold for `jitter_ms`, then signal.
    NotifyStop { sig: Sig, jitter_ms: u64 },
    /// Signal after a random delay within the baseline duration.
    RandomDelay { sig: Sig, delay_ms: u64 },
}

impl Curse for KillCurse {
    fn name(&self) -> &'static str {
        "kill"
    }

    fn description(&self) -> &'static str {
        "SIGKILL/SIGINT mid-write, many trials; fails on empty/truncated/unparseable files"
    }

    fn run(&self, ctx: &CurseCtx<'_>) -> Result<Outcome> {
        if ctx.baseline.written_files().is_empty() {
            return Ok(Outcome::skipped(
                "the baseline run does not write any files, so there is nothing to corrupt",
            ));
        }

        let targets = ctx.baseline.written_files();
        let mut rng = ctx.cfg.rng();
        let trials = ctx.cfg.trials;
        let mut failures: Vec<String> = Vec::new();
        let mut first_repro: Option<String> = None;
        let mut tested = 0u32;

        for trial in 0..trials {
            let strategy = pick_strategy(&mut rng, ctx.baseline.duration_ms.max(1));
            let result = run_trial(ctx, &targets, strategy, trial)?;
            tested += 1;
            if let Some(evidence) = result {
                failures.push(evidence);
                if first_repro.is_none() {
                    first_repro = Some(reproduce_line(ctx, strategy, trial));
                }
                // Enough evidence after 3 distinct failures; the rest is noise.
                if failures.len() >= 3 {
                    break;
                }
            }
        }

        if failures.is_empty() {
            let _ = tested;
            return Ok(Outcome::pass());
        }
        let evidence = dedup(failures);
        let repro = first_repro.unwrap_or_default();
        Ok(Outcome::fail(evidence, repro))
    }
}

fn pick_strategy(rng: &mut impl Rng, baseline_ms: u128) -> Strategy {
    let sig = if rng.gen_bool(0.7) {
        Sig::Kill
    } else {
        Sig::Int
    };
    let use_notify = rng.gen_bool(0.6);
    if use_notify {
        Strategy::NotifyStop {
            sig,
            jitter_ms: rng.gen_range(0..=3),
        }
    } else {
        let delay = rng.gen_range(0..=(baseline_ms as u64).max(50));
        Strategy::RandomDelay {
            sig,
            delay_ms: delay,
        }
    }
}

fn reproduce_line(ctx: &CurseCtx<'_>, strategy: Strategy, trial: u32) -> String {
    format!(
        "curs3d --seed {} --trials {} --curse kill -- {}  (failure hit on trial {}, strategy {:?})",
        ctx.cfg.seed,
        ctx.cfg.trials,
        ctx.cfg.command.join(" "),
        trial + 1,
        strategy
    )
}

fn run_trial(
    ctx: &CurseCtx<'_>,
    targets: &[String],
    strategy: Strategy,
    trial: u32,
) -> Result<Option<String>> {
    let copy = ctx.sandbox.fresh_copy()?;
    let mut watcher = Watcher::new()?;
    watcher.watch_tree(&copy.dir)?;

    let mut child = proc::spawn(&ctx.cfg.command, &copy, &[], proc::Io::Null)?;
    let pid = child.id() as i32;
    let deadline = Instant::now() + Duration::from_secs(ctx.cfg.timeout_secs.max(1));

    let mut kill_time: Option<(Sig, &'static str)> = None; // signal + how it was timed
    let random_deadline = match strategy {
        Strategy::RandomDelay { delay_ms, .. } => {
            Some(Instant::now() + Duration::from_millis(delay_ms))
        }
        _ => None,
    };

    // Main watch loop: react to file events or the random deadline.
    while Instant::now() < deadline {
        if let Some(rd) = random_deadline {
            if Instant::now() >= rd {
                let sig = match strategy {
                    Strategy::RandomDelay { sig, .. } => sig,
                    _ => unreachable!(),
                };
                proc::signal_group(&child, sig.as_i32());
                kill_time = Some((sig, "random delay"));
                break;
            }
        }
        match child.try_wait() {
            Ok(Some(_)) => break, // exited before we could kill it
            Ok(None) => {}
            Err(_) => break,
        }

        let events = watcher.wait_events(5);
        for ev in &events {
            if ev.mask & (mask::CREATE | mask::MOVED_TO | mask::MODIFY | mask::DELETE) != 0 {
                // Any write-ish activity counts: new files are potential targets.
                if let Strategy::NotifyStop { sig, jitter_ms } = strategy {
                    if should_stop_now(&child, ev, &copy.dir, targets) {
                        proc::signal_group(&child, libc::SIGSTOP);
                        std::thread::sleep(Duration::from_millis(jitter_ms));
                        proc::signal_group(&child, sig.as_i32());
                        if sig == Sig::Int {
                            // Let it try to handle the interrupt, like a user
                            // hitting Ctrl-C would.
                            proc::signal_group(&child, libc::SIGCONT);
                        }
                        kill_time = Some((sig, "file event"));
                        break;
                    }
                }
            }
        }
        if kill_time.is_some() {
            break;
        }
    }

    // Reap the child. SIGINT gets a grace period before SIGKILL.
    let (exit_code, clean_exit) = match kill_time {
        Some((Sig::Int, _)) => {
            let code = proc::wait_after_signal(&mut child, Duration::from_secs(2));
            (code, false)
        }
        Some((Sig::Kill, _)) => {
            proc::kill_group(&mut child);
            (None, false)
        }
        None => {
            // It died (or timed out) on its own.
            let code = proc::wait_after_signal(&mut child, Duration::from_secs(1));
            (code, true)
        }
    };
    let _ = exit_code;

    let trial_snap = Snapshot::take(&copy.dir)?;
    let tmp_files = list_dir(&copy.tmp);
    // Temp-file checks only make sense when the process finished on its own
    // (a SIGKILLed process cannot clean up, and shouldn't have to).
    let check_temp = clean_exit && kill_time.is_none();
    let mut findings = check::check_corruption(&trial_snap, ctx.baseline, check_temp);
    if check_temp {
        findings.extend(check::leaked_tmpdir(&ctx.baseline.tmp_leaked, &tmp_files));
    }

    if findings.is_empty() {
        return Ok(None);
    }
    let sig_desc = kill_time
        .map(|(sig, how)| format!("{} after {}", sig.name(), how))
        .unwrap_or_else(|| "on its own (no kill landed)".to_string());
    let evidence = findings
        .iter()
        .map(|f| {
            format!(
                "trial {}: {} — {} [killed by {}]",
                trial + 1,
                f.file,
                f.problem,
                sig_desc
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    let _ = pid;
    Ok(Some(evidence))
}

/// Whether this event means "the program is writing right now":
/// any modify/create/move, or an open of a known target file while the
/// process actually holds it open for writing (checked via /proc).
fn should_stop_now(
    child: &std::process::Child,
    ev: &crate::inotify::Event,
    root: &Path,
    targets: &[String],
) -> bool {
    if ev.mask & (mask::MODIFY | mask::CREATE | mask::MOVED_TO) != 0 {
        return true;
    }
    // IN_OPEN: only stop if the file is a baseline target AND the child holds
    // it open with write access (a read-only open is not "writing").
    if ev.mask & mask::OPEN != 0 {
        let rel = match ev.path.strip_prefix(root) {
            Ok(r) => r.to_string_lossy().into_owned(),
            Err(_) => return false,
        };
        if !targets.contains(&rel) {
            return false;
        }
        return child_has_write_open(child, &ev.path);
    }
    false
}

/// Does the child hold `path` open for writing? Uses /proc/<pid>/fd.
fn child_has_write_open(child: &std::process::Child, path: &Path) -> bool {
    let pid = child.id();
    let fd_dir = format!("/proc/{pid}/fd");
    let entries = match std::fs::read_dir(&fd_dir) {
        Ok(e) => e,
        Err(_) => return false,
    };
    for entry in entries.flatten() {
        let fd_name = entry.file_name();
        let link = match std::fs::read_link(entry.path()) {
            Ok(l) => l,
            Err(_) => continue,
        };
        if link != path {
            continue;
        }
        // Check the open flags in fdinfo.
        let fdinfo = format!("/proc/{pid}/fdinfo/{}", fd_name.to_string_lossy());
        let info = match std::fs::read_to_string(&fdinfo) {
            Ok(i) => i,
            Err(_) => continue,
        };
        for line in info.lines() {
            if let Some(rest) = line.strip_prefix("flags:") {
                if let Ok(flags) = u32::from_str_radix(rest.trim(), 8) {
                    // O_WRONLY=1, O_RDWR=2
                    if flags & 0o3 != 0 {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn list_dir(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            if e.file_type().map(|t| t.is_file()).unwrap_or(false) {
                out.push(e.file_name().to_string_lossy().into_owned());
            }
        }
    }
    out
}

fn dedup(items: Vec<String>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for item in items {
        let key = item.split(" — ").nth(1).unwrap_or(&item).to_string();
        if !seen.iter().any(|s| s.contains(&key)) {
            seen.push(item);
        }
    }
    seen
}
