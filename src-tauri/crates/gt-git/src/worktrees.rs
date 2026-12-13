//! Linked working trees (`git worktree`).

use crate::repo::{check_arg, Repo};
use gt_core::{AppError, AppResult, Worktree};

/// Parse `git worktree list --porcelain`: blocks of `key value` lines separated by blank lines.
pub fn parse_worktrees(raw: &str, current: &str) -> Vec<Worktree> {
    let norm = |p: &str| p.replace('\\', "/").trim_end_matches('/').to_lowercase();
    let mut out = Vec::new();
    for block in raw.split("\n\n") {
        let mut wt = Worktree::default();
        for line in block.lines() {
            let (k, v) = line.split_once(' ').unwrap_or((line, ""));
            match k {
                "worktree" => wt.path = v.to_string(),
                "HEAD" => wt.head = v.to_string(),
                "branch" => wt.branch = Some(v.strip_prefix("refs/heads/").unwrap_or(v).to_string()),
                "locked" => wt.locked = true,
                "prunable" => wt.prunable = true,
                _ => {}
            }
        }
        if !wt.path.is_empty() {
            wt.current = norm(&wt.path) == norm(current);
            out.push(wt);
        }
    }
    out
}

impl Repo {
    pub fn worktrees(&self) -> AppResult<Vec<Worktree>> {
        let out = self.git.read(&self.root, ["worktree", "list", "--porcelain"])?;
        Ok(parse_worktrees(&out.stdout_str(), &self.root.display().to_string()))
    }

    /// Add a worktree at `path`. With `new_branch` a branch of that name is created at `start`
    /// (default HEAD); otherwise `start` names an existing branch or commit to check out.
    pub fn add_worktree(&self, path: &str, start: Option<&str>, new_branch: Option<&str>) -> AppResult<()> {
        check_arg("path", path)?;
        let mut args = vec!["worktree".to_string(), "add".into()];
        if let Some(b) = new_branch {
            check_arg("branch name", b)?;
            self.git
                .read(&self.root, ["check-ref-format", "--branch", b])
                .map_err(|_| AppError::InvalidArgument(format!("invalid branch name: {b}")))?;
            args.extend(["-b".into(), b.into()]);
        } else if start.is_none() {
            return Err(AppError::InvalidArgument("name a branch or commit to check out".into()));
        }
        args.push(path.into());
        if let Some(s) = start {
            check_arg("start point", s)?;
            args.push(s.into());
        }
        self.git.write(&self.root, args).map(|_| ())
    }

    /// Remove a linked worktree. The main one cannot be removed; `force` discards local changes in it.
    pub fn remove_worktree(&self, path: &str, force: bool) -> AppResult<()> {
        check_arg("path", path)?;
        let all = self.worktrees()?;
        if all.first().is_some_and(|m| m.path == path) {
            return Err(AppError::InvalidArgument(
                "the main working tree cannot be removed".into(),
            ));
        }
        let mut args = vec!["worktree".to_string(), "remove".into()];
        if force {
            args.push("--force".into());
        }
        args.extend(["--".to_string(), path.to_string()]);
        self.git.write(&self.root, args).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_porcelain_blocks() {
        let raw = "worktree C:/r\nHEAD aaa\nbranch refs/heads/main\n\nworktree C:/r-x\nHEAD bbb\ndetached\nlocked reason\nprunable gone\n";
        let w = parse_worktrees(raw, "c:\\r");
        assert_eq!(w.len(), 2);
        assert!(w[0].current && w[0].branch.as_deref() == Some("main"));
        assert!(!w[1].current && w[1].branch.is_none() && w[1].locked && w[1].prunable);
    }
}
