//! The pipe curse: close stdout early, like piping into `head`. Fails if the
//! command panics or prints a traceback while handling the broken pipe.

use crate::curse::{Curse, CurseCtx, Outcome};
use crate::proc;
use crate::runner::truncate_str;
use anyhow::Result;
use std::io::Read;
use std::time::{Duration, Instant};

pub struct PipeCurse;

/// Read this many bytes before closing the pipe, like `head -c` would.
const READ_BEFORE_CLOSE: usize = 128;

impl Curse for PipeCurse {
    fn name(&self) -> &'static str {
        "pipe"
    }

    fn description(&self) -> &'static str {
        "closes stdout early like `head`; fails on panics or tracebacks"
    }

    fn run(&self, ctx: &CurseCtx<'_>) -> Result<Outcome> {
        if ctx.baseline.stdout.is_empty() {
            return Ok(Outcome::skipped(
                "the command prints nothing to stdout, so an early close cannot hurt it",
            ));
        }

        let copy = ctx.sandbox.fresh_copy()?;
        let mut child = proc::spawn(&ctx.cfg.command, &copy, &[], proc::Io::PipeHead)?;

        // stderr is captured for evidence; stdout is ours to close early.
        let stderr = child.stderr.take();
        let stdout = child.stdout.take();

        let mut seen = Vec::new();
        let mut closed = false;
        let deadline = Instant::now() + Duration::from_secs(ctx.cfg.timeout_secs.max(1));

        // Read a little, then close the read end while the writer still works.
        if let Some(mut out) = stdout {
            let mut chunk = [0u8; READ_BEFORE_CLOSE];
            'read: while seen.len() < READ_BEFORE_CLOSE {
                match out.read(&mut chunk[..READ_BEFORE_CLOSE - seen.len()]) {
                    Ok(0) => break 'read, // writer done already
                    Ok(n) => seen.extend_from_slice(&chunk[..n]),
                    Err(_) => break 'read,
                }
            }
            drop(out); // the early close: the writer's next write() fails
            closed = true;
        }

        // Drain stderr in the background while the child deals with EPIPE.
        let stderr_handle = std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut err) = stderr {
                let mut chunk = [0u8; 8192];
                loop {
                    match err.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if buf.len() < 64 * 1024 {
                                let take = n.min(64 * 1024 - buf.len());
                                buf.extend_from_slice(&chunk[..take]);
                            }
                        }
                    }
                }
            }
            buf
        });

        let (exit_code, timed_out, _) = proc::wait_with_timeout(&mut child, ctx.cfg.timeout_secs);
        let stderr = stderr_handle.join().unwrap_or_default();
        let _ = deadline;
        let _ = closed;

        if timed_out {
            return Ok(Outcome::fail(
                vec![
                    "the command hung after its stdout was closed early (like `... | head`)".into(),
                    format!(
                        "stderr: {}",
                        truncate_str(&String::from_utf8_lossy(&stderr), 400)
                    ),
                ],
                reproduce_line(ctx),
            ));
        }

        // The real check: a panic (Rust) or traceback (Python) while dying.
        let stderr_str = String::from_utf8_lossy(&stderr);
        if let Some(offender) = find_panic_or_traceback(&stderr_str) {
            return Ok(Outcome::fail(
                vec![
                    format!(
                        "the command panicked or printed a traceback after stdout was closed early \
                         (exit code {:?})",
                        exit_code
                    ),
                    format!("stderr: {}", truncate_str(&offender, 600)),
                ],
                reproduce_line(ctx),
            ));
        }

        Ok(Outcome::pass())
    }
}

/// Pull the offending lines out of stderr: a Rust panic message, a Python
/// traceback, or a fatal EPIPE-style error.
fn find_panic_or_traceback(stderr: &str) -> Option<String> {
    let panic_markers = [
        "panicked at",
        "Traceback (most recent call last)",
        "BrokenPipeError",
        "failed printing to stdout",
        "write error",
    ];
    let lines: Vec<&str> = stderr.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        for marker in panic_markers {
            if line.contains(marker) {
                let start = i.saturating_sub(2);
                let end = (i + 12).min(lines.len());
                return Some(lines[start..end].join("\n"));
            }
        }
    }
    None
}

fn reproduce_line(ctx: &CurseCtx<'_>) -> String {
    format!(
        "curs3d --seed {} --curse pipe -- {}  (equivalent to: ... | head -c 128)",
        ctx.cfg.seed,
        ctx.cfg.command.join(" ")
    )
}
