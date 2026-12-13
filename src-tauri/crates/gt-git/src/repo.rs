use crate::runner::Git;
use crate::status::{self, STATUS_ARGS};
use gt_core::{AppError, AppResult, RepoStatus};
use std::path::{Path, PathBuf};

/// A repository root plus the runner used to inspect it.
#[derive(Clone)]
pub struct Repo {
    pub(crate) git: Git,
    pub(crate) root: PathBuf,
}

impl Repo {
    /// Resolve the repository containing `path`.
    pub fn open(git: Git, path: &Path) -> AppResult<Self> {
        if !path.is_dir() {
            return Err(AppError::NotARepo(path.display().to_string()));
        }
        let out = git.read(path, ["rev-parse", "--show-toplevel"])?;
        let top = out.stdout_str();
        let top = top.trim();
        if top.is_empty() {
            return Err(AppError::NotARepo(path.display().to_string()));
        }
        Ok(Repo {
            git,
            root: PathBuf::from(top),
        })
    }

    /// Create a repository in an existing directory (`git init`) and open it.
    pub fn init(git: Git, path: &Path) -> AppResult<Self> {
        if !path.is_dir() {
            return Err(AppError::InvalidArgument(format!(
                "not a directory: {}",
                path.display()
            )));
        }
        git.write(path, ["init"])?;
        Self::open(git, path)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn git(&self) -> &Git {
        &self.git
    }

    pub fn status(&self) -> AppResult<RepoStatus> {
        let out = self.git.read(&self.root, STATUS_ARGS)?;
        let mut s = status::parse(&self.root.display().to_string(), &out.stdout_str())?;
        s.operation = self.operation();
        s.step = self.rebase_step();
        Ok(s)
    }

    /// Detect a paused operation from the marker files in `.git`. Worktrees and submodules
    /// (where `.git` is a file) report none rather than guessing.
    /// `done/total` for a rebase in progress, read from git's own state files.
    fn rebase_step(&self) -> Option<String> {
        let dir = self.root.join(".git").join("rebase-merge");
        let read = |f: &str| std::fs::read_to_string(dir.join(f)).ok().map(|s| s.trim().to_string());
        Some(format!("{}/{}", read("msgnum")?, read("end")?))
    }

    pub(crate) fn operation(&self) -> Option<String> {
        let dir = self.root.join(".git");
        if !dir.is_dir() {
            return None;
        }
        let marks = [
            ("rebase-merge", "rebasing"),
            ("rebase-apply", "rebasing"),
            ("MERGE_HEAD", "merging"),
            ("CHERRY_PICK_HEAD", "cherry-picking"),
            ("REVERT_HEAD", "reverting"),
            ("BISECT_LOG", "bisecting"),
        ];
        marks
            .iter()
            .find(|(f, _)| dir.join(f).exists())
            .map(|(_, n)| n.to_string())
    }

    /// Stage paths (`git add -- <paths>`). Paths are always passed after `--`.
    pub fn stage(&self, paths: &[String]) -> AppResult<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut args = vec!["add".to_string(), "--".to_string()];
        args.extend(paths.iter().cloned());
        self.git.write(&self.root, args).map(|_| ())
    }

    /// Unstage paths without touching the working tree.
    pub fn unstage(&self, paths: &[String]) -> AppResult<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut args = vec!["restore".to_string(), "--staged".to_string(), "--".to_string()];
        args.extend(paths.iter().cloned());
        self.git.write(&self.root, args).map(|_| ())
    }

    /// Create a commit from the index. `message` is passed via argv, never a shell.
    pub fn commit(&self, summary: &str, description: &str) -> AppResult<()> {
        self.commit_with(summary, description, false)
    }

    /// With `amend`, an empty summary keeps the previous message (`--amend --no-edit`).
    pub fn commit_with(&self, summary: &str, description: &str, amend: bool) -> AppResult<()> {
        self.commit_opts(summary, description, amend, false)
    }

    /// `no_verify` skips the pre-commit and commit-msg hooks (`--no-verify`).
    pub fn commit_opts(&self, summary: &str, description: &str, amend: bool, no_verify: bool) -> AppResult<()> {
        let mut args = vec!["commit".to_string()];
        if no_verify {
            args.push("--no-verify".to_string());
        }
        if summary.trim().is_empty() {
            if amend {
                args.extend(["--amend".to_string(), "--no-edit".to_string()]);
                return self.git.write(&self.root, args).map(|_| ());
            }
            return Err(AppError::InvalidArgument("commit summary is empty".into()));
        }
        if amend {
            args.push("--amend".to_string());
        }
        args.extend(["-m".to_string(), summary.to_string()]);
        if !description.trim().is_empty() {
            args.push("-m".to_string());
            args.push(description.to_string());
        }
        self.git.write(&self.root, args).map(|_| ())
    }
}

/// Reject names that git could parse as options or that are otherwise unusable as ref/path input.
pub(crate) fn check_arg(kind: &str, s: &str) -> AppResult<()> {
    if s.is_empty() || s.starts_with('-') || s.contains('\0') || s.contains('\n') {
        return Err(AppError::InvalidArgument(format!("invalid {kind}: {s:?}")));
    }
    Ok(())
}
