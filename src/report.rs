//! The final report: colored table for humans, JSON for CI.

use crate::curse::{CurseResult, Status};
use crate::runner::Baseline;
use owo_colors::OwoColorize;
use serde::Serialize;

#[derive(Serialize)]
pub struct JsonReport {
    pub version: String,
    pub command: Vec<String>,
    pub seed: u64,
    pub baseline: JsonBaseline,
    pub curses: Vec<JsonCurse>,
    pub summary: JsonSummary,
}

#[derive(Serialize)]
pub struct JsonBaseline {
    pub exit_code: Option<i32>,
    pub duration_ms: u128,
}

#[derive(Serialize)]
pub struct JsonCurse {
    pub name: String,
    pub description: String,
    pub status: Status,
    pub evidence: Vec<String>,
    pub reproduce: Option<String>,
    pub note: Option<String>,
}

#[derive(Serialize)]
pub struct JsonSummary {
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
    /// Survival score over the curses that applied: passed / (passed + failed).
    pub survival_score: f64,
}

pub fn render(
    results: &[CurseResult],
    baseline: &Baseline,
    cmd: &[String],
    seed: u64,
    json: bool,
    color: bool,
) {
    if json {
        render_json(results, baseline, cmd, seed);
    } else {
        render_table(results, cmd, seed, color);
    }
}

fn render_json(results: &[CurseResult], baseline: &Baseline, cmd: &[String], seed: u64) {
    let report = build_report(results, baseline, cmd, seed);
    match serde_json::to_string_pretty(&report) {
        Ok(s) => println!("{s}"),
        Err(e) => eprintln!("curs3d: error serializing report: {e}"),
    }
}

fn build_report(
    results: &[CurseResult],
    baseline: &Baseline,
    cmd: &[String],
    seed: u64,
) -> JsonReport {
    let passed = results
        .iter()
        .filter(|r| r.outcome.status == Status::Pass)
        .count();
    let failed = results
        .iter()
        .filter(|r| r.outcome.status == Status::Fail)
        .count();
    let skipped = results
        .iter()
        .filter(|r| r.outcome.status == Status::Skipped)
        .count();
    let applicable = passed + failed;
    JsonReport {
        version: env!("CARGO_PKG_VERSION").to_string(),
        command: cmd.to_vec(),
        seed,
        baseline: JsonBaseline {
            exit_code: baseline.exit_code,
            duration_ms: baseline.duration_ms,
        },
        curses: results
            .iter()
            .map(|r| JsonCurse {
                name: r.name.clone(),
                description: r.description.clone(),
                status: r.outcome.status,
                evidence: r.outcome.evidence.clone(),
                reproduce: r.outcome.reproduce.clone(),
                note: r.outcome.note.clone(),
            })
            .collect(),
        summary: JsonSummary {
            passed,
            failed,
            skipped,
            survival_score: if applicable == 0 {
                1.0
            } else {
                passed as f64 / applicable as f64
            },
        },
    }
}

fn render_table(results: &[CurseResult], cmd: &[String], seed: u64, color: bool) {
    let mut passed = 0;
    let mut failed = 0;
    let mut skipped = 0;

    println!("{}", bold_ul("curs3d", color));
    println!("command:  {}", cmd.join(" "));
    println!("seed:     {seed}  (reproduce any failure with this seed)");
    println!();

    for r in results {
        let status_word = match r.outcome.status {
            Status::Pass => {
                passed += 1;
                green("pass", color)
            }
            Status::Fail => {
                failed += 1;
                red_bold("FAIL", color)
            }
            Status::Skipped => {
                skipped += 1;
                yellow("skip", color)
            }
        };
        println!("  {status_word:<8} {}", bold(&r.name, color));
        println!("          {}", dim(&r.description, color));
        if let Some(note) = &r.outcome.note {
            println!("          {} {}", yellow("note:", color), note);
        }
        for ev in &r.outcome.evidence {
            println!("          {} {}", red_bold("evidence:", color), ev);
        }
        if let Some(repro) = &r.outcome.reproduce {
            println!("          {} {}", cyan("reproduce:", color), repro);
        }
        println!();
    }

    let applicable = passed + failed;
    let score = if applicable == 0 {
        100
    } else {
        passed * 100 / applicable
    };
    println!(
        "{} {}/{} curses survived ({} failed, {} skipped) — survival score {}%",
        bold("summary", color),
        passed,
        applicable,
        failed,
        skipped,
        score
    );
    if failed > 0 {
        println!(
            "{}",
            red(
                "some curses found real problems — see evidence above",
                color
            )
        );
    }
}

// The styling helpers gate every escape sequence behind `color`, so
// --color never / non-tty auto output is plain text.

fn green(s: &str, color: bool) -> String {
    if color {
        s.green().to_string()
    } else {
        s.to_string()
    }
}
fn red(s: &str, color: bool) -> String {
    if color {
        s.red().to_string()
    } else {
        s.to_string()
    }
}
fn red_bold(s: &str, color: bool) -> String {
    if color {
        s.red().bold().to_string()
    } else {
        s.to_string()
    }
}
fn yellow(s: &str, color: bool) -> String {
    if color {
        s.yellow().to_string()
    } else {
        s.to_string()
    }
}
fn cyan(s: &str, color: bool) -> String {
    if color {
        s.cyan().to_string()
    } else {
        s.to_string()
    }
}
fn bold(s: &str, color: bool) -> String {
    if color {
        s.bold().to_string()
    } else {
        s.to_string()
    }
}
fn bold_ul(s: &str, color: bool) -> String {
    if color {
        s.bold().underline().to_string()
    } else {
        s.to_string()
    }
}
fn dim(s: &str, color: bool) -> String {
    if color {
        s.bright_black().to_string()
    } else {
        s.to_string()
    }
}
