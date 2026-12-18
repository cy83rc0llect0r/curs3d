//! Spawning the command under test and waiting for it with a timeout.
//!
//! Every run happens inside a fresh copy of the original directory with
//! HOME/TMPDIR pointed inside it — never in the real directory.
//! Children get their own process group so curses can signal the whole tree.

use crate::sandbox::CopyDir;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// How to wire up the child's stdin/stdout/stderr.
#[derive(Clone, Copy)]
pub enum Io {
    /// stdout+stderr captured (baseline, no-tty, names).
    Capture,
    /// stdout is a pipe curs3d reads from and closes early, like `head`.
    /// The curse drives the pipe itself, so spawn leaves stdout piped.
    PipeHead,
    /// Everything to /dev/null (kill trials).
    Null,
}

pub struct RunOutput {
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl RunOutput {
    pub fn succeeded(&self) -> bool {
        self.exit_code == Some(0) && !self.timed_out
    }
}

const OUTPUT_CAP: usize = 64 * 1024;

/// Run the command once, capturing output, with a timeout in seconds.
pub fn run_capture(
    command: &[String],
    copy: &CopyDir,
    extra_env: &[(String, String)],
    timeout_secs: u64,
) -> anyhow::Result<RunOutput> {
    let mut child = spawn(command, copy, extra_env, Io::Capture)?;
    let out = capture_and_wait(&mut child, timeout_secs);
    Ok(out)
}

/// Drain a piped child's stdout/stderr in threads and wait with timeout.
/// Output is capped at OUTPUT_CAP bytes per stream.
pub fn capture_and_wait(child: &mut Child, timeout_secs: u64) -> RunOutput {
    let stdout = reader_thread(child.stdout.take());
    let stderr = reader_thread(child.stderr.take());
    let (exit_code, timed_out, _) = wait_with_timeout(child, timeout_secs);
    RunOutput {
        exit_code,
        timed_out,
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    }
}

fn reader_thread<R: Read + Send + 'static>(r: Option<R>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut r = match r {
            Some(r) => r,
            None => return Vec::new(),
        };
        let mut buf = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            match r.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if buf.len() < OUTPUT_CAP {
                        let take = n.min(OUTPUT_CAP - buf.len());
                        buf.extend_from_slice(&chunk[..take]);
                    }
                    // Keep draining even past the cap so the child never blocks.
                }
            }
        }
        buf
    })
}

/// Take a piped child's stdout/stderr and start draining them in threads.
/// Returns the two join handles (stdout, stderr); join them after the child
/// is reaped. Used when several children must be waited on together.
pub fn take_streams(
    child: &mut Child,
) -> (
    std::thread::JoinHandle<Vec<u8>>,
    std::thread::JoinHandle<Vec<u8>>,
) {
    let stdout = reader_thread(child.stdout.take());
    let stderr = reader_thread(child.stderr.take());
    (stdout, stderr)
}

/// Spawn with a cleared environment: only PATH, HOME, TMPDIR and whatever
/// `extra_env` provides survive — cron-like. Also starts a new session
/// (setsid): no controlling terminal.
pub fn spawn_minimal_env(
    command: &[String],
    copy: &CopyDir,
    extra_env: &[(String, String)],
    io: Io,
) -> anyhow::Result<Child> {
    use std::os::unix::process::CommandExt;
    let mut cmd = build_command(command, copy, extra_env, io, false);
    cmd.env_clear();
    for (k, v) in copy.env() {
        cmd.env(k, v);
    }
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let program = &command[0];
    cmd.spawn()
        .map_err(|e| anyhow::anyhow!("spawning '{}': {e}", program))
}

/// Spawn the command in the given copy. HOME/TMPDIR always point inside the
/// copy; `extra_env` adds or overrides variables (e.g. a minimal cron-like env).
pub fn spawn(
    command: &[String],
    copy: &CopyDir,
    extra_env: &[(String, String)],
    io: Io,
) -> anyhow::Result<Child> {
    let program = &command[0];
    let mut cmd = build_command(command, copy, extra_env, io, true);
    cmd.spawn()
        .map_err(|e| anyhow::anyhow!("spawning '{}': {e}", program))
}

fn build_command(
    command: &[String],
    copy: &CopyDir,
    extra_env: &[(String, String)],
    io: Io,
    own_group: bool,
) -> Command {
    let mut cmd = Command::new(&command[0]);
    cmd.args(&command[1..]).current_dir(&copy.dir);
    if own_group {
        // own process group: curses can signal the whole tree
        cmd.process_group(0);
    }
    for (k, v) in copy.env() {
        cmd.env(k, v);
    }
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    match io {
        Io::Capture | Io::PipeHead => {
            cmd.stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
        }
        Io::Null => {
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
        }
    }
    cmd
}

/// Wait for the child up to `timeout_secs`. On timeout, kill it (and its
/// process group) and report `timed_out`.
pub fn wait_with_timeout(child: &mut Child, timeout_secs: u64) -> (Option<i32>, bool, u128) {
    let started = Instant::now();
    let deadline = started + Duration::from_secs(timeout_secs.max(1));
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return (status.code(), false, started.elapsed().as_millis()),
            Ok(None) => {}
            Err(_) => return (None, false, started.elapsed().as_millis()),
        }
        if Instant::now() >= deadline {
            kill_group(child);
            return (None, true, started.elapsed().as_millis());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Kill the child and its whole process group, hard.
pub fn kill_group(child: &mut Child) {
    let pid = child.id() as i32;
    unsafe {
        libc::kill(-pid, libc::SIGKILL);
        libc::kill(pid, libc::SIGKILL);
    }
    let _ = child.wait();
}

/// Send a signal to the child's process group.
pub fn signal_group(child: &Child, sig: i32) {
    let pid = child.id() as i32;
    unsafe {
        libc::kill(-pid, sig);
        libc::kill(pid, sig);
    }
}

/// Wait for the child to die on its own after a signal, then SIGKILL as a
/// fallback. Returns the exit code.
pub fn wait_after_signal(child: &mut Child, grace: Duration) -> Option<i32> {
    let deadline = Instant::now() + grace;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.code(),
            Ok(None) => {}
            Err(_) => return None,
        }
        if Instant::now() >= deadline {
            kill_group(child);
            return None;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}
