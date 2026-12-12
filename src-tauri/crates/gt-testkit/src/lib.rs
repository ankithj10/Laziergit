//! Throwaway fixture repositories for tests. Drives the real `git` CLI.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

static COUNTER: AtomicU32 = AtomicU32::new(0);

pub struct Fixture {
    dir: PathBuf,
}

impl Fixture {
    /// Create an empty repo on branch `main` with a fixed identity.
    pub fn new() -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("lazier-git-fixture-{}-{}", std::process::id(), n));
        std::fs::create_dir_all(&dir).expect("create fixture dir");
        let f = Fixture { dir };
        f.git(&["init", "-b", "main"]);
        f.git(&["config", "user.name", "Test User"]);
        f.git(&["config", "user.email", "test@example.com"]);
        f.git(&["config", "commit.gpgsign", "false"]);
        f.git(&["config", "core.autocrlf", "false"]);
        f
    }

    pub fn path(&self) -> &Path {
        &self.dir
    }

    pub fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(&self.dir)
            .args(args)
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    pub fn write(&self, rel: &str, contents: &str) -> &Self {
        let p = self.dir.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).expect("create parent");
        }
        std::fs::write(p, contents).expect("write file");
        self
    }

    pub fn commit_file(&self, rel: &str, contents: &str, msg: &str) -> &Self {
        self.write(rel, contents);
        self.git(&["add", "--", rel]);
        self.git(&["commit", "-m", msg]);
        self
    }
}

impl Default for Fixture {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
