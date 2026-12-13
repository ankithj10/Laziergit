use crate::repo::{check_arg, Repo};
use gt_core::{brand, AppError, AppResult};

impl Repo {
    /// `mode`: `ff` (fast-forward when possible), `no-ff` (always a merge commit) or `squash`.
    /// A conflicting merge returns `Conflict` and leaves the repo mid-merge for the resolver or `merge_abort`.
    pub fn merge(&self, branch: &str, mode: &str) -> AppResult<()> {
        check_arg("branch", branch)?;
        let flag = match mode {
            "ff" => "--ff",
            "no-ff" => "--no-ff",
            "squash" => "--squash",
            other => return Err(AppError::InvalidArgument(format!("unknown merge mode: {other}"))),
        };
        self.git
            .write(&self.root, ["merge", flag, "--no-edit", branch])
            .map(|_| ())
            .map_err(|e| {
                // Git reports conflicts on stdout and leaves stderr empty, so the generic
                // classifier cannot see them; the paused-merge marker is authoritative.
                if self.operation().as_deref() == Some("merging") {
                    AppError::Conflict(format!(
                        "merging {branch} stopped with conflicts; resolve them or abort the merge"
                    ))
                } else {
                    e
                }
            })
    }

    pub fn merge_abort(&self) -> AppResult<()> {
        self.git.write(&self.root, ["merge", "--abort"]).map(|_| ())
    }

    /// `mode`: `soft`, `mixed` or `hard`. A hard reset first records HEAD under the backup
    /// namespace so the discarded commits stay reachable.
    pub fn reset(&self, target: &str, mode: &str) -> AppResult<()> {
        check_arg("target", target)?;
        let flag = match mode {
            "soft" => "--soft",
            "mixed" => "--mixed",
            "hard" => "--hard",
            other => return Err(AppError::InvalidArgument(format!("unknown reset mode: {other}"))),
        };
        if mode == "hard" {
            self.backup_head();
        }
        self.git.write(&self.root, ["reset", flag, target]).map(|_| ())
    }

    /// Best effort: an unborn branch has no HEAD to save.
    pub(crate) fn backup_head(&self) {
        let Ok(out) = self.git.read(&self.root, ["rev-parse", "-q", "--verify", "HEAD"]) else {
            return;
        };
        let oid = out.stdout_str();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let name = format!("{}{stamp}", brand::BACKUP_REF_NAMESPACE);
        let _ = self.git.write(&self.root, ["update-ref", name.as_str(), oid.trim()]);
    }
}
