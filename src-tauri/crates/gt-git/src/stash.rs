use crate::repo::{check_arg, Repo};
use gt_core::{brand, AppError, AppResult, StashEntry};

const FORMAT: &str = "--format=%gs%x1f%ct";

pub fn parse(raw: &str) -> Vec<StashEntry> {
    raw.lines()
        .enumerate()
        .filter_map(|(i, line)| {
            let (msg, time) = line.split_once('\x1f')?;
            Some(StashEntry {
                index: i as u32,
                message: msg.to_string(),
                time: time.trim().parse().unwrap_or(0),
            })
        })
        .collect()
}

fn name(index: u32) -> String {
    format!("stash@{{{index}}}")
}

impl Repo {
    pub fn stashes(&self) -> AppResult<Vec<StashEntry>> {
        let out = self.git.read(&self.root, ["stash", "list", FORMAT])?;
        Ok(parse(&out.stdout_str()))
    }

    pub fn stash_push(&self, message: &str, include_untracked: bool) -> AppResult<()> {
        let mut args = vec!["stash".to_string(), "push".to_string()];
        if include_untracked {
            args.push("--include-untracked".into());
        }
        if !message.trim().is_empty() {
            check_arg("stash message", message)?;
            args.extend(["-m".into(), message.trim().to_string()]);
        }
        self.git.write(&self.root, args).map(|_| ())
    }

    /// Stash with a scope: `all` (tracked + untracked), `tracked`, `staged` (needs git 2.35) or `keep-index`
    /// (stash everything but leave the staged changes in place). `paths` limits the stash to those files.
    pub fn stash_push_scoped(&self, message: &str, scope: &str, paths: &[String]) -> AppResult<()> {
        let mut args = vec!["stash".to_string(), "push".to_string()];
        match scope {
            "all" => args.push("--include-untracked".into()),
            "tracked" => {}
            "staged" => args.push("--staged".into()),
            "keep-index" => args.extend(["--keep-index".into(), "--include-untracked".into()]),
            other => return Err(AppError::InvalidArgument(format!("unknown stash scope: {other}"))),
        }
        if !message.trim().is_empty() {
            check_arg("stash message", message)?;
            args.extend(["-m".into(), message.trim().to_string()]);
        }
        if !paths.is_empty() {
            args.push("--".into());
            args.extend(paths.iter().cloned());
        }
        self.git.write(&self.root, args).map(|_| ())
    }

    /// Give a stash a new message. Git has no rename, so the commit is stored again under the new message
    /// first and only then is the old entry dropped: a failure in between leaves a duplicate, never a loss.
    pub fn stash_rename(&self, index: u32, message: &str) -> AppResult<()> {
        check_arg("stash message", message.trim())?;
        let sha = self
            .git
            .read(&self.root, ["rev-parse", "--verify", name(index).as_str()])?
            .stdout_str();
        let sha = sha.trim();
        self.git
            .write(&self.root, ["stash", "store", "-m", message.trim(), sha])?;
        // The stored copy is now stash@{0}; the original moved down one place.
        self.stash_drop(index + 1)
    }

    pub fn stash_apply(&self, index: u32) -> AppResult<()> {
        self.git
            .write(&self.root, ["stash".to_string(), "apply".into(), name(index)])
            .map(|_| ())
    }

    pub fn stash_pop(&self, index: u32) -> AppResult<()> {
        self.git
            .write(&self.root, ["stash".to_string(), "pop".into(), name(index)])
            .map(|_| ())
    }

    pub fn stash_drop(&self, index: u32) -> AppResult<()> {
        self.git
            .write(&self.root, ["stash".to_string(), "drop".into(), name(index)])
            .map(|_| ())
    }

    /// Reset the working tree and index to HEAD and remove untracked files (ignored files stay).
    ///
    /// Nothing is destroyed outright: everything is first saved as a stash (untracked files
    /// included) named after [`brand::NUKE_STASH_PREFIX`], so a mistaken nuke is one `stash pop`
    /// away. Refused while a merge/rebase is paused, because stash cannot capture unmerged paths
    /// and a plain hard reset would silently lose the resolution work.
    pub fn nuke_working_tree(&self) -> AppResult<()> {
        if let Some(op) = self.operation() {
            return Err(AppError::InvalidArgument(format!(
                "finish or abort the {op} operation before cleaning the working tree"
            )));
        }
        if self.status()?.entries.is_empty() {
            return Ok(());
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let msg = format!("{} {stamp}", brand::NUKE_STASH_PREFIX);
        self.stash_push(&msg, true).map_err(|e| match e {
            AppError::Unknown(m) if m.contains("initial commit") => {
                AppError::InvalidArgument("there is no commit to reset to yet".into())
            }
            other => other,
        })
    }

    /// Create a branch from the commit the stash was made on and apply it there (`stash branch`).
    pub fn stash_branch(&self, index: u32, branch: &str) -> AppResult<()> {
        check_arg("branch", branch)?;
        self.git
            .write(
                &self.root,
                ["stash".to_string(), "branch".into(), branch.to_string(), name(index)],
            )
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_list() {
        let v = parse("WIP on main: abc msg\x1f1700000000\nOn x: hi\x1f1600000000\n");
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].index, 1);
        assert_eq!(v[1].message, "On x: hi");
        assert_eq!(v[0].time, 1_700_000_000);
    }

    #[test]
    fn names_use_braces() {
        assert_eq!(name(3), "stash@{3}");
    }
}
