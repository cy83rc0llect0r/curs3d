//! Minimal inotify wrapper (Linux) used by the kill curse to react to file
//! activity inside the run copy: it watches directories for create/move and
//! individual files for open/modify, and auto-watches newly created files.

use std::collections::HashMap;
use std::ffi::CString;
use std::path::{Path, PathBuf};

#[allow(clippy::upper_case_acronyms)]
pub mod mask {
    pub const MODIFY: u32 = libc::IN_MODIFY;
    pub const ATTRIB: u32 = libc::IN_ATTRIB;
    pub const CLOSE_WRITE: u32 = libc::IN_CLOSE_WRITE;
    pub const OPEN: u32 = libc::IN_OPEN;
    pub const CREATE: u32 = libc::IN_CREATE;
    pub const DELETE: u32 = libc::IN_DELETE;
    pub const MOVED_FROM: u32 = libc::IN_MOVED_FROM;
    pub const MOVED_TO: u32 = libc::IN_MOVED_TO;
}

pub const DIR_EVENTS: u32 =
    mask::CREATE | mask::DELETE | mask::MOVED_FROM | mask::MOVED_TO | mask::ATTRIB;
pub const FILE_EVENTS: u32 = mask::OPEN | mask::MODIFY | mask::CLOSE_WRITE | mask::ATTRIB;

/// One inotify event, resolved to a path (absolute, inside the watched root).
#[derive(Debug, Clone)]
pub struct Event {
    pub path: PathBuf,
    pub mask: u32,
}

enum Target {
    Dir(PathBuf),
    File(PathBuf),
}

pub struct Watcher {
    fd: i32,
    wds: HashMap<i32, Target>,
}

impl Watcher {
    pub fn new() -> std::io::Result<Watcher> {
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Watcher {
            fd,
            wds: HashMap::new(),
        })
    }

    /// Recursively watch `root`: dirs for create/delete/move, files for
    /// open/modify. New files created during the run are watched on their
    /// IN_CREATE event.
    pub fn watch_tree(&mut self, root: &Path) -> std::io::Result<()> {
        for entry in walkdir::WalkDir::new(root)
            .follow_links(false)
            .sort_by_file_name()
        {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };
            let ft = entry.file_type();
            if ft.is_dir() {
                self.add_watch(entry.path(), DIR_EVENTS)?;
            } else if ft.is_file() {
                self.add_watch(entry.path(), FILE_EVENTS)?;
            }
        }
        Ok(())
    }

    fn add_watch(&mut self, path: &Path, events: u32) -> std::io::Result<()> {
        let cstr = match CString::new(path.as_os_str().as_encoded_bytes()) {
            Ok(c) => c,
            Err(_) => return Ok(()), // path with NUL bytes: skip silently
        };
        let wd = unsafe { libc::inotify_add_watch(self.fd, cstr.as_ptr(), events) };
        if wd < 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::ENOENT) {
                return Ok(()); // vanished between walk and add: fine
            }
            return Err(err);
        }
        let target = if events == DIR_EVENTS {
            Target::Dir(path.to_path_buf())
        } else {
            Target::File(path.to_path_buf())
        };
        self.wds.insert(wd, target);
        Ok(())
    }

    /// Block up to `timeout_ms` for an event, then drain everything pending.
    /// Returns resolved events; empty on timeout.
    pub fn wait_events(&mut self, timeout_ms: i32) -> Vec<Event> {
        let mut fds = [libc::pollfd {
            fd: self.fd,
            events: libc::POLLIN,
            revents: 0,
        }];
        let r = unsafe { libc::poll(fds.as_mut_ptr(), 1, timeout_ms) };
        if r <= 0 {
            return Vec::new();
        }
        self.read_pending().unwrap_or_default()
    }

    /// Drain all currently pending events (nonblocking).
    fn read_pending(&mut self) -> std::io::Result<Vec<Event>> {
        let mut raw: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 32 * 1024];
        loop {
            let n = unsafe {
                libc::read(
                    self.fd,
                    chunk.as_mut_ptr() as *mut libc::c_void,
                    chunk.len(),
                )
            };
            if n < 0 {
                let err = std::io::Error::last_os_error();
                match err.raw_os_error() {
                    Some(libc::EAGAIN) => break,
                    Some(libc::EINTR) => continue,
                    _ => return Err(err),
                }
            }
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&chunk[..n as usize]);
            if (n as usize) < chunk.len() {
                break;
            }
        }

        let mut events = Vec::new();
        let mut offset = 0usize;
        let hdr_size = std::mem::size_of::<libc::inotify_event>();
        while offset + hdr_size <= raw.len() {
            let hdr: *const libc::inotify_event =
                unsafe { raw.as_ptr().add(offset) as *const libc::inotify_event };
            let (wd, mask, len) = unsafe { ((*hdr).wd, (*hdr).mask, (*hdr).len) };
            let name_off = offset + hdr_size;
            let name_end = (name_off + len as usize).min(raw.len());
            let name_bytes = &raw[name_off..name_end];
            let name = name_bytes.split(|&b| b == 0).next().unwrap_or(&[]);

            let target = self.wds.get(&wd);
            if let Some(t) = target {
                let base = match t {
                    Target::Dir(p) => p.clone(),
                    Target::File(p) => p.clone(),
                };
                let path = if name.is_empty() {
                    base
                } else {
                    base.join(String::from_utf8_lossy(name).into_owned())
                };
                // New file inside a watched dir: watch it too, so its
                // open/modify events are seen from now on.
                if mask & mask::CREATE != 0 && matches!(t, Target::Dir(_)) && path.is_file() {
                    let _ = self.add_watch(&path, FILE_EVENTS);
                }
                events.push(Event { path, mask });
            }
            offset = name_off + len as usize;
        }
        Ok(events)
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe { libc::close(self.fd) };
    }
}
