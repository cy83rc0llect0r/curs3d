use crate::config::Config;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// Owns the temp-root for one curs3d invocation. Each run (baseline or curse
/// trial) gets its own copy of the original directory inside this root, with
/// HOME and TMPDIR pointed inside it.
pub struct Sandbox {
    root: TempDir,
    source: PathBuf,
}

/// The per-run copy: a directory tree plus a scratch dir used for HOME/TMPDIR.
pub struct CopyDir {
    _keep: TempDir, // the copy's own parent, deleted on drop
    pub dir: PathBuf,
    pub home: PathBuf,
    pub tmp: PathBuf,
}

impl CopyDir {
    /// The environment for a run inside this copy: cwd + HOME + TMPDIR inside.
    pub fn env(&self) -> Vec<(String, String)> {
        vec![
            ("HOME".to_string(), self.home.to_string_lossy().into_owned()),
            (
                "TMPDIR".to_string(),
                self.tmp.to_string_lossy().into_owned(),
            ),
        ]
    }
}

impl Sandbox {
    pub fn new(cfg: &Config) -> Result<Sandbox> {
        let source = std::env::current_dir().context("getting current directory")?;
        if !source.is_dir() {
            anyhow::bail!("current directory is not a directory: {}", source.display());
        }
        let root = tempfile::Builder::new()
            .prefix("curs3d-")
            .tempdir()
            .context("creating temp root")?;
        // Sanity: never accidentally point at something outside the temp root.
        let root_canon = root.path().canonicalize()?;
        if !root_canon.starts_with(std::env::temp_dir()) {
            anyhow::bail!("refusing to run: temp root outside system temp dir");
        }
        let _ = cfg;
        Ok(Sandbox { root, source })
    }

    /// Create a fresh copy of the original directory for one run.
    pub fn fresh_copy(&self) -> Result<CopyDir> {
        self.fresh_copy_in("work")
    }

    /// Create a fresh copy at a (possibly hostile) relative path inside the
    /// run root, e.g. "کار directory با فاصله" for the names curse.
    pub fn fresh_copy_in(&self, rel: &str) -> Result<CopyDir> {
        let run_root = tempfile::Builder::new()
            .prefix("run-")
            .tempdir_in(self.root.path())
            .context("creating run dir")?;
        let dir = run_root.path().join(rel);
        copy_dir(&self.source, &dir)?;
        let home = run_root.path().join("home");
        std::fs::create_dir_all(&home)?;
        let tmp = run_root.path().join("tmp");
        std::fs::create_dir_all(&tmp)?;
        Ok(CopyDir {
            _keep: run_root,
            dir,
            home,
            tmp,
        })
    }
}

fn copy_dir(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst).with_context(|| format!("creating {}", dst.display()))?;
    let mut stack = vec![src.to_path_buf()];
    while let Some(cur) = stack.pop() {
        for entry in std::fs::read_dir(&cur)
            .with_context(|| format!("reading {}", cur.display()))?
            .flatten()
        {
            let path = entry.path();
            let name = entry.file_name();
            // Never copy VCS metadata or curs3d's own temp artifacts.
            if name == ".git" {
                continue;
            }
            let target = dst.join(entry.file_name());
            let ft = entry.file_type()?;
            if ft.is_dir() {
                std::fs::create_dir_all(&target)?;
                stack.push(path);
            } else if ft.is_symlink() {
                let link = std::fs::read_link(&path)?;
                let _ = std::fs::remove_file(&target);
                std::os::unix::fs::symlink(link, &target)?;
            } else {
                std::fs::copy(&path, &target).with_context(|| {
                    format!("copying {} -> {}", path.display(), target.display())
                })?;
            }
        }
    }
    Ok(())
}
