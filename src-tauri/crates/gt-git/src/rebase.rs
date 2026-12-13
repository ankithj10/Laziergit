//! Rebasing the current branch onto another, and driving a paused rebase.

use crate::repo::{check_arg, Repo};
use gt_core::{AppError, AppResult};

impl Repo {
    /// `git rebase <onto>`. A conflict leaves the rebase paused (`operation == "rebasing"`).
    pub fn rebase(&self, onto: &str) -> AppResult<()> {
        check_arg("branch", onto)?;
        if let Some(op) = self.operation() {
            return Err(AppError::InvalidArgument(format!(
                "finish or abort the {op} operation first"
            )));
        }
        self.backup_head();
        if self.supports_update_refs() {
            self.drive(["rebase", "--update-refs", onto])
        } else {
            self.drive(["rebase", onto])
        }
    }

    pub fn rebase_continue(&self) -> AppResult<()> {
        self.drive(["rebase", "--continue"])
    }

    pub fn rebase_skip(&self) -> AppResult<()> {
        self.drive(["rebase", "--skip"])
    }

    pub fn rebase_abort(&self) -> AppResult<()> {
        self.git.write(&self.root, ["rebase", "--abort"]).map(|_| ())
    }

    /// Run a rebase command with a no-op editor (commit messages are kept as they are).
    /// When git stops mid-rebase its exit status is non-zero; report that as `Conflict` so the UI
    /// moves to the resolver instead of showing an opaque failure.
    fn drive<const N: usize>(&self, args: [&str; N]) -> AppResult<()> {
        let res = self.git.write_env(&self.root, args, &[("GIT_EDITOR", "true")]);
        match res {
            Err(e) if self.operation().as_deref() == Some("rebasing") => Err(AppError::Conflict(format!(
                "rebase stopped; resolve the conflicts, stage the files, then continue (or skip/abort). {e}"
            ))),
            other => other.map(|_| ()),
        }
    }
}
