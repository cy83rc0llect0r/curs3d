use anyhow::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;

/// How much of each file we remember verbatim (for parseability checks).
const CONTENT_CAP: usize = 64 * 1024;

/// Path (relative, /-separated) -> size, sha256, and capped content.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Snapshot {
    pub files: BTreeMap<String, FileState>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileState {
    pub size: u64,
    pub hash: String,
    /// Content for files up to CONTENT_CAP; needed to compare parseability
    /// between the baseline and curs3d runs. None for larger files.
    #[serde(skip)]
    pub content: Option<Vec<u8>>,
}

impl Snapshot {
    pub fn take(dir: &Path) -> Result<Snapshot> {
        let mut files = BTreeMap::new();
        for entry in walkdir::WalkDir::new(dir)
            .follow_links(false)
            .sort_by_file_name()
        {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue, // unreadable entries are recorded as absent
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let rel = match entry.path().strip_prefix(dir) {
                Ok(p) => p.to_string_lossy().replace('\\', "/"),
                Err(_) => continue,
            };
            if rel.is_empty() {
                continue;
            }
            let bytes = std::fs::read(entry.path()).unwrap_or_default();
            let hash = hex(&Sha256::digest(&bytes));
            let content = if bytes.len() <= CONTENT_CAP {
                Some(bytes)
            } else {
                None
            };
            files.insert(
                rel,
                FileState {
                    size: content.as_ref().map(|c| c.len() as u64).unwrap_or_else(|| {
                        std::fs::metadata(entry.path())
                            .map(|m| m.len())
                            .unwrap_or(0)
                    }),
                    hash,
                    content,
                },
            );
        }
        Ok(Snapshot { files })
    }
}

pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}
