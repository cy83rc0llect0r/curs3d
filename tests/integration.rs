//! Integration tests, run against the real `curs3d` binary.
//!
//! Fixtures are built inline (temp dirs with small programs) so the tests are
//! self-contained. Kill-curse tests use the todo.py example pattern:
//! non-atomic rewrite must fail, atomic os.replace rewrite must pass.

use assert_cmd::Command;
use predicates::prelude::PredicateBooleanExt;
use predicates::str::contains;
use std::fs;
use tempfile::TempDir;

const BROKEN_TODO: &str = r#"
import json, sys
TASKS = "tasks.json"
try:
    tasks = json.load(open(TASKS))
except FileNotFoundError:
    tasks = []
if len(sys.argv) >= 3 and sys.argv[1] == "add":
    tasks.append({"title": sys.argv[2], "done": False})
with open(TASKS, "w") as f:
    json.dump(tasks, f, indent=2)
"#;

const FIXED_TODO: &str = r#"
import json, os, sys, tempfile
TASKS = "tasks.json"
try:
    tasks = json.load(open(TASKS))
except FileNotFoundError:
    tasks = []
if len(sys.argv) >= 3 and sys.argv[1] == "add":
    tasks.append({"title": sys.argv[2], "done": False})
fd, tmp = tempfile.mkstemp(dir=".", prefix=".tasks-", suffix=".tmp")
with os.fdopen(fd, "w") as f:
    json.dump(tasks, f, indent=2)
    f.flush()
    os.fsync(f.fileno())
os.replace(tmp, TASKS)
"#;

fn curs3d() -> Command {
    Command::cargo_bin("curs3d").expect("curs3d binary built")
}

/// Write a file and make it executable (for ./script.sh fixtures).
fn write_exec(dir: &TempDir, name: &str, content: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.path().join(name);
    fs::write(&path, content).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn todo_dir(script: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("todo.py"), script).unwrap();
    fs::write(dir.path().join("tasks.json"), "[]").unwrap();
    dir
}

// ---------------------------------------------------------------- baseline

#[test]
fn baseline_failure_stops_everything_with_exit_2() {
    let dir = TempDir::new().unwrap();
    write_exec(&dir, "fail.sh", "#!/bin/sh\nexit 3\n");
    curs3d()
        .current_dir(dir.path())
        .args(["--timeout", "10"])
        .arg("--")
        .args(["./fail.sh"])
        .assert()
        .failure()
        .code(2)
        .stderr(contains("baseline run failed"));
}

#[test]
fn baseline_timeout_stops_everything_with_exit_2() {
    let dir = TempDir::new().unwrap();
    write_exec(&dir, "sleep.sh", "#!/bin/sh\nsleep 60\n");
    curs3d()
        .current_dir(dir.path())
        .env("TMPDIR", std::env::temp_dir()) // sandbox sanity needs real temp
        .args(["--timeout", "2"])
        .arg("--")
        .args(["./sleep.sh"])
        .assert()
        .failure()
        .code(2)
        .stderr(contains("timed out"));
}

#[test]
fn never_runs_in_the_real_directory() {
    let dir = todo_dir(BROKEN_TODO);
    let before = fs::read_to_string(dir.path().join("tasks.json")).unwrap();
    curs3d()
        .current_dir(dir.path())
        .args(["--trials", "5", "--timeout", "15", "--curse", "kill"])
        .arg("--")
        .args(["python3", "todo.py", "add", "milk"])
        .assert()
        .code(1); // the broken todo fails the kill curse — that's expected here
    let after = fs::read_to_string(dir.path().join("tasks.json")).unwrap();
    assert_eq!(before, after, "the real tasks.json must never be touched");
}
// ------------------------------------------------------------------- kill

#[test]
fn kill_curse_fails_on_non_atomic_rewrite() {
    let dir = todo_dir(BROKEN_TODO);
    curs3d()
        .current_dir(dir.path())
        .args([
            "--trials",
            "25",
            "--timeout",
            "20",
            "--curse",
            "kill",
            "--seed",
            "7",
        ])
        .arg("--")
        .args(["python3", "todo.py", "add", "milk"])
        .assert()
        .failure()
        .code(1)
        .stdout(
            contains("kill")
                .and(contains("FAIL"))
                .and(contains("evidence"))
                .and(contains("tasks.json"))
                .and(contains("reproduce:")),
        );
}

#[test]
fn kill_curse_passes_on_atomic_rewrite() {
    let dir = todo_dir(FIXED_TODO);
    curs3d()
        .current_dir(dir.path())
        .args([
            "--trials",
            "25",
            "--timeout",
            "20",
            "--curse",
            "kill",
            "--seed",
            "7",
        ])
        .arg("--")
        .args(["python3", "todo.py", "add", "milk"])
        .assert()
        .success()
        .code(0)
        .stdout(contains("pass").and(contains("kill")));
}

#[test]
fn kill_curse_skips_when_nothing_is_written() {
    let dir = TempDir::new().unwrap();
    write_exec(&dir, "noop.sh", "#!/bin/sh\necho hi\n");
    fs::write(dir.path().join("data.txt"), "hello\n").unwrap();
    curs3d()
        .current_dir(dir.path())
        .args(["--trials", "5", "--timeout", "10", "--curse", "kill"])
        .arg("--")
        .args(["./noop.sh"])
        .assert()
        .success()
        .code(0)
        .stdout(contains("skip").and(contains("does not write any files")));
}

// ------------------------------------------------------------------- json

#[test]
fn json_report_for_ci() {
    let dir = todo_dir(BROKEN_TODO);
    let out = curs3d()
        .current_dir(dir.path())
        .args([
            "--json",
            "--trials",
            "25",
            "--timeout",
            "20",
            "--curse",
            "kill",
            "--seed",
            "7",
        ])
        .arg("--")
        .args(["python3", "todo.py", "add", "milk"])
        .assert()
        .failure()
        .code(1)
        .get_output()
        .stdout
        .clone();
    let v: serde_json::Value = serde_json::from_slice(&out).expect("valid JSON report");
    assert_eq!(v["summary"]["failed"], serde_json::json!(1));
    let curses = v["curses"].as_array().unwrap();
    assert!(curses
        .iter()
        .any(|c| c["name"] == "kill" && c["status"] == "fail"));
}

// ------------------------------------------------------------------- misc

#[test]
fn unknown_curse_is_an_error() {
    let dir = todo_dir(BROKEN_TODO);
    curs3d()
        .current_dir(dir.path())
        .args(["--curse", "nope", "--timeout", "10"])
        .arg("--")
        .args(["true"])
        .assert()
        .failure()
        .code(2)
        .stderr(contains("unknown curse"));
}

// ------------------------------------------------------------------ names

#[test]
fn names_curse_fails_on_unquoted_shell_expansion() {
    let dir = TempDir::new().unwrap();
    // $1 unquoted: a file argument containing spaces breaks cp.
    write_exec(&dir, "backup.sh", "#!/bin/sh\ncp $1 backup.json\n");
    fs::write(dir.path().join("tasks.json"), "{}").unwrap();
    curs3d()
        .current_dir(dir.path())
        .args(["--timeout", "10", "--curse", "names", "--seed", "7"])
        .arg("--")
        .args(["./backup.sh", "tasks.json"])
        .assert()
        .failure()
        .code(1)
        .stdout(
            contains("FAIL")
                .and(contains("names"))
                .and(contains("evidence")),
        );
}

#[test]
fn names_curse_passes_when_args_are_quoted() {
    let dir = TempDir::new().unwrap();
    write_exec(&dir, "backup.sh", "#!/bin/sh\ncp \"$1\" backup.json\n");
    fs::write(dir.path().join("tasks.json"), "{}").unwrap();
    curs3d()
        .current_dir(dir.path())
        .args(["--timeout", "10", "--curse", "names", "--seed", "7"])
        .arg("--")
        .args(["./backup.sh", "tasks.json"])
        .assert()
        .success()
        .code(0)
        .stdout(contains("pass").and(contains("names")));
}

// ------------------------------------------------------------------- pipe

#[test]
fn pipe_curse_fails_on_unhandled_broken_pipe() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("spam.py"),
        "import sys
for i in range(200000):
    print(f'line {i}')
",
    )
    .unwrap();
    curs3d()
        .current_dir(dir.path())
        .args(["--timeout", "20", "--curse", "pipe"])
        .arg("--")
        .args(["python3", "spam.py"])
        .assert()
        .failure()
        .code(1)
        .stdout(contains("FAIL").and(contains("BrokenPipeError")));
}

#[test]
fn pipe_curse_passes_when_sigpipe_is_handled() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("spam_ok.py"),
        "import signal, sys
signal.signal(signal.SIGPIPE, signal.SIG_DFL)
for i in range(200000):
    print(f'line {i}')
",
    )
    .unwrap();
    curs3d()
        .current_dir(dir.path())
        .args(["--timeout", "20", "--curse", "pipe"])
        .arg("--")
        .args(["python3", "spam_ok.py"])
        .assert()
        .success()
        .code(0)
        .stdout(contains("pass").and(contains("pipe")));
}

#[test]
fn pipe_curse_skips_when_no_output() {
    let dir = todo_dir(BROKEN_TODO);
    curs3d()
        .current_dir(dir.path())
        .args(["--timeout", "10", "--curse", "pipe"])
        .arg("--")
        .args(["python3", "todo.py", "add", "milk"])
        .assert()
        .success()
        .code(0)
        .stdout(contains("skip").and(contains("prints nothing")));
}

// ----------------------------------------------------------------- no-tty

#[test]
fn no_tty_curse_fails_when_it_hangs_without_a_terminal() {
    let dir = TempDir::new().unwrap();
    // Hangs only when the environment is stripped down (like cron): the
    // baseline inherits CURS3D_DEMO_VAR and finishes instantly.
    write_exec(
        &dir,
        "crontrap.sh",
        "#!/bin/sh\n[ -n \"$CURS3D_DEMO_VAR\" ] || sleep 300\n",
    );
    curs3d()
        .env("CURS3D_DEMO_VAR", "1")
        .current_dir(dir.path())
        .args(["--timeout", "3", "--curse", "no-tty"])
        .arg("--")
        .args(["./crontrap.sh"])
        .assert()
        .failure()
        .code(1)
        .stdout(
            contains("FAIL")
                .and(contains("no-tty"))
                .and(contains("hung")),
        );
}

#[test]
fn no_tty_curse_passes_for_cron_friendly_commands() {
    let dir = todo_dir(FIXED_TODO);
    curs3d()
        .current_dir(dir.path())
        .args(["--timeout", "20", "--curse", "no-tty"])
        .arg("--")
        .args(["python3", "todo.py", "add", "milk"])
        .assert()
        .success()
        .code(0)
        .stdout(contains("pass").and(contains("no-tty")));
}

// ------------------------------------------------------------------ twins

#[test]
fn twins_curse_fails_on_lost_update() {
    let dir = TempDir::new().unwrap();
    // Read-modify-write with a wide race window: two concurrent copies both
    // read 0 and both write 1, so one increment is lost.
    write_exec(
        &dir,
        "incr.sh",
        "#!/bin/sh\nn=$(cat count 2>/dev/null || echo 0)\nsleep 0.3\necho $((n+1)) > count\n",
    );
    fs::write(dir.path().join("count"), "0").unwrap();
    curs3d()
        .current_dir(dir.path())
        .args(["--timeout", "15", "--curse", "twins"])
        .arg("--")
        .args(["./incr.sh"])
        .assert()
        .failure()
        .code(1)
        .stdout(
            contains("FAIL")
                .and(contains("lost update"))
                .and(contains("reproduce:")),
        );
}

#[test]
fn twins_curse_passes_with_flock() {
    let dir = TempDir::new().unwrap();
    // Same read-modify-write, but serialized with flock: no lost update.
    write_exec(
        &dir,
        "incr_locked.sh",
        "#!/bin/sh\n(\n flock 9\n n=$(cat count 2>/dev/null || echo 0)\n sleep 0.3\n echo $((n+1)) > count\n) 9>.lock\n",
    );
    fs::write(dir.path().join("count"), "0").unwrap();
    curs3d()
        .current_dir(dir.path())
        .args(["--timeout", "15", "--curse", "twins"])
        .arg("--")
        .args(["./incr_locked.sh"])
        .assert()
        .success()
        .code(0)
        .stdout(contains("pass").and(contains("twins")));
}

// ---------------------------------------------------------------- plugins

const TZ_PLUGIN: &str = include_str!("../examples/plugins/curs3d-curse-tz");

fn plugin_dir() -> TempDir {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("curs3d-curse-tz");
    fs::write(&path, TZ_PLUGIN).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

fn path_with(dir: &TempDir) -> String {
    format!(
        "{}:{}",
        dir.path().display(),
        std::env::var("PATH").unwrap_or_default()
    )
}

#[test]
fn plugin_runs_when_explicitly_enabled_and_passes() {
    let plugins = plugin_dir();
    let dir = todo_dir(FIXED_TODO);
    curs3d()
        .env("PATH", path_with(&plugins))
        .current_dir(dir.path())
        .args(["--timeout", "15", "--curse", "tz"])
        .arg("--")
        .args(["python3", "todo.py", "add", "milk"])
        .assert()
        .success()
        .code(0)
        .stdout(contains("pass").and(contains("tz")));
}

#[test]
fn plugin_failure_is_reported_with_evidence() {
    let plugins = plugin_dir();
    let dir = TempDir::new().unwrap();
    // Breaks only when the local UTC offset exceeds +12h (Kiritimati).
    fs::write(
        dir.path().join("tzpick.py"),
        "import sys, datetime
off = datetime.datetime.now().astimezone().utcoffset()\nif off > datetime.timedelta(hours=12):\n    sys.exit(1)\n",
    )
    .unwrap();
    curs3d()
        .env("PATH", path_with(&plugins))
        .current_dir(dir.path())
        .args(["--timeout", "15", "--curse", "tz"])
        .arg("--")
        .args(["python3", "tzpick.py"])
        .assert()
        .failure()
        .code(1)
        .stdout(
            contains("FAIL")
                .and(contains("evidence"))
                .and(contains("Kiritimati")),
        );
}

#[test]
fn plugins_never_run_unless_enabled() {
    let plugins = plugin_dir();
    let dir = TempDir::new().unwrap();
    curs3d()
        .env("PATH", path_with(&plugins))
        .current_dir(dir.path())
        .args(["--timeout", "10"])
        .arg("--")
        .args(["python3", "-c", "print('hi')"])
        .assert()
        .success() // only built-ins ran; none fail for this command
        .stdout(contains("kill").and(contains("twins")))
        // no plugin row in the report: the word "tz" never appears
        .stdout(predicates::boolean::PredicateBooleanExt::not(contains(
            "tz",
        )));
}

#[test]
fn invalid_plugin_json_is_a_curs3d_error() {
    use std::os::unix::fs::PermissionsExt;
    let plugins = TempDir::new().unwrap();
    let path = plugins.path().join("curs3d-curse-bad");
    fs::write(
        &path,
        "#!/bin/sh\n[ \"$1\" = info ] && echo 'not json' && exit 0\necho '{oops}'\n",
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let dir = todo_dir(FIXED_TODO);
    curs3d()
        .env("PATH", path_with(&plugins))
        .current_dir(dir.path())
        .args(["--timeout", "10", "--curse", "bad"])
        .arg("--")
        .args(["python3", "todo.py", "add", "milk"])
        .assert()
        .failure()
        .code(2)
        .stderr(contains("invalid JSON"));
}

#[test]
fn list_shows_builtin_and_plugin_curses() {
    let plugins = plugin_dir();
    curs3d()
        .env("PATH", path_with(&plugins))
        .arg("list")
        .assert()
        .success()
        .stdout(
            contains("kill")
                .and(contains("no-tty"))
                .and(contains("tz"))
                .and(contains("[plugin]")),
        );
}

// ------------------------------------------------------------ shipped demos

fn example_dir(script: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    let src = format!("{}/examples/{script}", env!("CARGO_MANIFEST_DIR"));
    fs::copy(&src, dir.path().join(script)).unwrap();
    fs::write(dir.path().join("tasks.json"), "[]").unwrap();
    dir
}

#[test]
fn shipped_todo_example_fails_kill_and_twins() {
    let dir = example_dir("todo.py");
    curs3d()
        .current_dir(dir.path())
        .args([
            "--seed",
            "7",
            "--timeout",
            "60",
            "--",
            "python3",
            "todo.py",
            "add",
            "milk",
        ])
        .assert()
        .code(1)
        .stdout(
            contains("FAIL")
                .and(contains("kill"))
                .and(contains("twins")),
        );
}

#[test]
fn shipped_todo_fixed_example_passes_everything() {
    let dir = example_dir("todo_fixed.py");
    curs3d()
        .current_dir(dir.path())
        .args([
            "--seed",
            "7",
            "--timeout",
            "60",
            "--",
            "python3",
            "todo_fixed.py",
            "add",
            "milk",
        ])
        .assert()
        .code(0);
}
