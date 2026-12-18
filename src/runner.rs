use crate::config::Config;
use crate::curse::{CurseCtx, CurseResult};
use crate::sandbox::Sandbox;
use crate::snapshot::Snapshot;
use anyhow::{bail, Context, Result};

/// Record of the no-curse run: everything curses compare against.
#[derive(Debug)]
pub struct Baseline {
    /// None if killed by a signal we could not interpret.
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub duration_ms: u128,
    /// Truncated captured output (evidence only).
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// Tree before the run and after the run.
    pub before: Snapshot,
    pub after: Snapshot,
    /// Files the baseline run leaves in its private TMPDIR (consistent
    /// behavior; curs3d runs are only faulted for leaks beyond this).
    pub tmp_leaked: Vec<String>,
}

pub struct Runner {
    pub cfg: Config,
    pub sandbox: Sandbox,
}

impl Runner {
    pub fn new(cfg: Config, sandbox: Sandbox) -> Runner {
        Runner { cfg, sandbox }
    }

    /// Run the command once with no curse. Returns None (and prints why) if
    /// the baseline itself fails — there is nothing to compare against then.
    pub fn baseline(&self) -> Result<Option<Baseline>> {
        let copy = self.sandbox.fresh_copy()?;
        let before = Snapshot::take(&copy.dir)?;
        let started = std::time::Instant::now();
        let out = crate::proc::run_capture(&self.cfg.command, &copy, &[], self.cfg.timeout_secs)?;
        let after = Snapshot::take(&copy.dir)?;
        let tmp_leaked = list_files(&copy.tmp);
        let baseline = Baseline {
            exit_code: out.exit_code,
            timed_out: out.timed_out,
            duration_ms: started.elapsed().as_millis(),
            stdout: out.stdout,
            stderr: out.stderr,
            before,
            after,
            tmp_leaked,
        };
        if baseline.timed_out {
            eprintln!(
                "curs3d: baseline run timed out after {}s — not running any curses.",
                self.cfg.timeout_secs
            );
            return Ok(None);
        }
        if !baseline.succeeded() {
            eprintln!(
                "curs3d: baseline run failed (exit code {:?}) — not running any curses.",
                baseline.exit_code
            );
            eprintln!("  command: {}", self.cfg.command.join(" "));
            if !baseline.stderr.is_empty() {
                eprintln!(
                    "  stderr: {}",
                    truncate_str(&String::from_utf8_lossy(&baseline.stderr), 400)
                );
            }
            return Ok(None);
        }
        Ok(Some(baseline))
    }

    /// Run each built-in curse (or the explicitly selected ones) and collect results.
    pub fn run_curses(&self, baseline: &Baseline) -> Result<Vec<CurseResult>> {
        let ctx = CurseCtx {
            cfg: &self.cfg,
            sandbox: &self.sandbox,
            baseline,
        };
        let curses = crate::curse::builtin_curses();
        let selected = match &self.cfg.selection {
            crate::config::Selection::BuiltIns => None,
            crate::config::Selection::Named(names) => Some(names),
        };
        let mut results = Vec::new();
        for curse in curses {
            let chosen = match selected {
                None => true,
                Some(names) => names.iter().any(|n| n == curse.name()),
            };
            if !chosen {
                continue;
            }
            let outcome = curse
                .run(&ctx)
                .with_context(|| format!("curse '{}' errored", curse.name()))?;
            results.push(CurseResult {
                name: curse.name().to_string(),
                description: curse.description().to_string(),
                outcome,
            });
        }
        // Explicitly named curses that aren't built-in: plugins. They run only
        // when named — never by default — because they are arbitrary code.
        if let Some(names) = selected {
            let plugins = crate::plugin::Plugin::discover();
            for name in names {
                if results.iter().any(|r| &r.name == name) {
                    continue;
                }
                let plugin = plugins
                    .iter()
                    .find(|p| &p.name == name)
                    .with_context(|| format!("unknown curse '{name}' (see `curs3d list`)"))?;
                let info = plugin
                    .info()
                    .with_context(|| format!("plugin '{name}' info failed"))?;
                let outcome = plugin
                    .run(&ctx, baseline)
                    .with_context(|| format!("plugin '{name}' run failed"))?;
                results.push(CurseResult {
                    name: info.name,
                    description: info.description,
                    outcome,
                });
            }
            // Anything still unaccounted for is a typo or a missing executable.
            for name in names {
                if !results.iter().any(|r| &r.name == name) {
                    bail!("unknown curse '{name}' (see `curs3d list`)");
                }
            }
        }
        Ok(results)
    }
}

impl Baseline {
    pub fn succeeded(&self) -> bool {
        self.exit_code == Some(0) && !self.timed_out
    }

    /// Files the baseline run wrote: created or modified. These are the
    /// interesting targets for the kill curse.
    pub fn written_files(&self) -> Vec<String> {
        let mut targets: Vec<String> = Vec::new();
        for (path, after) in &self.after.files {
            match self.before.files.get(path) {
                Some(pre) if pre == after => {} // unchanged
                _ => targets.push(path.clone()),
            }
        }
        // Files the baseline read but did not change can still be the target
        // of a rewrite-in-place (open "w") — we cannot tell reads from writes
        // from snapshots alone, so unchanged files that exist are secondary
        // candidates. The kill curse primarily watches changed/created files.
        targets
    }
}

fn list_files(dir: &std::path::Path) -> Vec<String> {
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

pub fn truncate_str(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        let mut cut = max;
        while cut > 0 && !s.is_char_boundary(cut) {
            cut -= 1;
        }
        format!("{}…", &s[..cut])
    }
}
