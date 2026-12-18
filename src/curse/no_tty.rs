//! The no-tty curse: run like cron does — no terminal, closed stdin, a
//! minimal environment. Fails if the command hangs past --timeout.

use crate::curse::{Curse, CurseCtx, Outcome};
use crate::proc;
use crate::runner::truncate_str;
use anyhow::Result;

pub struct NoTtyCurse;

impl Curse for NoTtyCurse {
    fn name(&self) -> &'static str {
        "no-tty"
    }

    fn description(&self) -> &'static str {
        "no terminal, stdin closed, minimal env (like cron); fails if it hangs"
    }

    fn run(&self, ctx: &CurseCtx<'_>) -> Result<Outcome> {
        // A minimal, cron-like environment: no locale fanciness, no user
        // conveniences. PATH stays so commands resolve.
        let copy = ctx.sandbox.fresh_copy()?;
        let home = copy.home.to_string_lossy().into_owned();
        let tmpdir = copy.tmp.to_string_lossy().into_owned();
        let env: Vec<(String, String)> = vec![
            (
                "PATH".to_string(),
                std::env::var("PATH").unwrap_or_default(),
            ),
            ("HOME".to_string(), home),
            ("TMPDIR".to_string(), tmpdir),
            ("LANG".to_string(), "C".to_string()),
            ("LC_ALL".to_string(), "C".to_string()),
        ];

        // Start a new session with a cleared, minimal env: no controlling
        // terminal even if curs3d itself runs in one. stdin is /dev/null
        // (spawn always does this), like cron.
        let mut child = proc::spawn_minimal_env(&ctx.cfg.command, &copy, &env, proc::Io::Capture)?;
        let out = proc::capture_and_wait(&mut child, ctx.cfg.timeout_secs);

        if out.timed_out {
            return Ok(Outcome::fail(
                vec![
                    "the command hung with no terminal, closed stdin and a minimal \
                     environment (like a cron job)"
                        .into(),
                    format!(
                        "hung for more than {}s before being killed",
                        ctx.cfg.timeout_secs
                    ),
                ],
                reproduce_line(ctx),
            ));
        }

        // Not a failure per spec, but worth surfacing: a cron-style run that
        // errors while the interactive baseline worked.
        if ctx.baseline.exit_code == Some(0) && out.exit_code != Some(0) {
            return Ok(Outcome {
                status: crate::curse::Status::Pass,
                evidence: vec![],
                reproduce: None,
                note: Some(format!(
                    "note: exited with code {:?} under cron-like conditions \
                     (baseline exits 0); stderr: {}",
                    out.exit_code,
                    truncate_str(String::from_utf8_lossy(&out.stderr).trim_end(), 300)
                )),
            });
        }

        Ok(Outcome::pass())
    }
}

fn reproduce_line(ctx: &CurseCtx<'_>) -> String {
    format!(
        "curs3d --seed {} --curse no-tty -- {}  (equivalent to: env -i PATH=$PATH HOME=$HOME TMPDIR=$TMPDIR LANG=C setsid ... </dev/null)",
        ctx.cfg.seed,
        ctx.cfg.command.join(" ")
    )
}
