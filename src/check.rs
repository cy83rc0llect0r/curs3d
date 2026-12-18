//! Post-run integrity checks: did a run leave files empty, truncated,
//! unparseable, or temp files behind? Shared by the kill and twins curses.

use crate::runner::Baseline;
use crate::snapshot::Snapshot;

#[derive(Debug, Clone)]
pub struct Finding {
    pub file: String,
    pub problem: String,
}

impl Finding {
    fn new(file: &str, problem: String) -> Finding {
        Finding {
            file: file.to_string(),
            problem,
        }
    }
}

/// Is `name` a plausible temp-file name?
fn looks_temp(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.ends_with(".tmp")
        || lower.ends_with(".temp")
        || lower.ends_with(".swp")
        || lower.ends_with('~')
        || lower.starts_with(".#")
        || lower.starts_with('#')
        || lower.starts_with(".tmp")
}

/// Parse this content given the file's extension. None: not a known data format.
fn parseable(name: &str, content: &[u8]) -> Option<bool> {
    let lower = name.to_lowercase();
    if lower.ends_with(".json") {
        Some(serde_json::from_slice::<serde_json::Value>(content).is_ok())
    } else if lower.ends_with(".toml") {
        Some(toml::from_str::<toml::Value>(&String::from_utf8_lossy(content)).is_ok())
    } else if lower.ends_with(".yaml") || lower.ends_with(".yml") {
        Some(serde_yaml::from_str::<serde_yaml::Value>(&String::from_utf8_lossy(content)).is_ok())
    } else {
        None
    }
}

/// Compare a trial's final state against the baseline and report damage.
///
/// A killed run legitimately may not have finished, so a file that is merely
/// missing or still at its pre-run state is NOT damage. Damage is:
/// - a file the baseline leaves non-empty ending up empty,
/// - a file that parses in the baseline but not after the trial,
/// - a file the baseline leaves untouched ending up smaller than it started,
/// - (when `check_temp`) temp files left behind after a clean exit.
pub fn check_corruption(trial: &Snapshot, baseline: &Baseline, check_temp: bool) -> Vec<Finding> {
    let mut findings = Vec::new();

    for (file, trial_state) in &trial.files {
        let base_state = baseline.after.files.get(file);
        let before_state = baseline.before.files.get(file);

        // 1. Empty: the run leaves a 0-byte file where the baseline (or the
        //    pre-run state) had content.
        if trial_state.size == 0 {
            let nonempty = base_state.map(|b| b.size > 0).unwrap_or(false)
                || before_state.map(|b| b.size > 0).unwrap_or(false);
            if nonempty {
                findings.push(Finding::new(
                    file,
                    format!(
                        "left empty (0 bytes; baseline ends with {} bytes)",
                        base_state
                            .map(|b| b.size)
                            .unwrap_or_else(|| before_state.map(|b| b.size).unwrap_or(0))
                    ),
                ));
                continue;
            }
        }

        // 2. Unparseable: valid data file in the baseline, invalid now.
        if trial_state.size > 0 {
            if let (Some(base_content), Some(trial_content)) = (
                base_state.and_then(|b| b.content.as_ref()),
                trial_state.content.as_ref(),
            ) {
                if let (Some(base_ok), Some(trial_ok)) = (
                    parseable(file, base_content),
                    parseable(file, trial_content),
                ) {
                    if base_ok && !trial_ok {
                        findings.push(Finding::new(
                            file,
                            "truncated or unparseable data file (the baseline version parses cleanly)".into(),
                        ));
                        continue;
                    }
                }
            }
        }

        // 3. Truncated: a file the baseline does not change (before == after)
        //    is now smaller than it started.
        if let (Some(base), Some(pre)) = (base_state, before_state) {
            if base == pre && trial_state.size < pre.size && trial_state != pre {
                findings.push(Finding::new(
                    file,
                    format!(
                        "truncated ({} bytes; expected {})",
                        trial_state.size, pre.size
                    ),
                ));
            }
        }
    }

    // 4. Temp files left behind (only meaningful after a clean exit).
    if check_temp {
        for file in trial.files.keys() {
            if baseline.after.files.contains_key(file) || baseline.before.files.contains_key(file) {
                continue;
            }
            let name = file.rsplit('/').next().unwrap_or(file);
            if looks_temp(name) {
                findings.push(Finding::new(file, "temp file left behind".into()));
            }
        }
    }

    findings
}

/// Files left in the run's private TMPDIR (which starts empty): leaked temp
/// files. Only meaningful after a clean exit; anything the baseline run also
/// leaves there is consistent behavior, not curse-induced damage.
pub fn leaked_tmpdir(baseline_tmp: &[String], tmp_files: &[String]) -> Vec<Finding> {
    tmp_files
        .iter()
        .filter(|f| !baseline_tmp.contains(f))
        .map(|f| Finding::new(f, "leaked file in TMPDIR".into()))
        .collect()
}
