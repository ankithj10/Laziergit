//! Stacked branches: several local branches whose tips lie on one line of unpushed commits.
//! History rewrites move them along (`update-ref` todo lines, ADR 7), and the whole stack can be pushed at once.

use crate::runner::OpControl;
use crate::Repo;
use gt_core::{AppError, AppResult, StackBranch};
use std::collections::HashMap;

/// git 2.38 added `rebase --update-refs` and the `update-ref` todo command.
pub(crate) const UPDATE_REFS_MIN: (u32, u32, u32) = (2, 38, 0);

/// How many unpushed commits below HEAD `stack()` looks through; deeper branches are not shown as stack members.
const STACK_SCAN_LIMIT: u32 = 1000;

impl Repo {
    pub(crate) fn supports_update_refs(&self) -> bool {
        self.git.version >= UPDATE_REFS_MIN
    }

    /// Local branches other than the current one, as (name, tip). Branches checked out in another
    /// worktree are left out: a rebase here cannot move them.
    pub(crate) fn movable_branches(&self) -> AppResult<Vec<(String, String)>> {
        let current = self
            .git
            .read(&self.root, ["symbolic-ref", "--short", "-q", "HEAD"])
            .map(|o| o.stdout_str().trim().to_string())
            .unwrap_or_default();
        let out = self.git.read(
            &self.root,
            [
                "for-each-ref",
                "--format=%(refname:short)%09%(objectname)%09%(worktreepath)",
                "refs/heads",
            ],
        )?;
        Ok(out
            .stdout_str()
            .lines()
            .filter_map(|line| {
                let f: Vec<&str> = line.split('\t').collect();
                (f.len() >= 3 && f[0] != current && f[2].is_empty()).then(|| (f[0].to_string(), f[1].to_string()))
            })
            .collect())
    }

    /// Movable branches that point at an unpushed commit below HEAD, oldest first.
    pub(crate) fn branches_in_unpushed_range(&self) -> AppResult<Vec<(String, String)>> {
        let movable = self.movable_branches()?;
        // No other local branch: nothing can be in range, and the walk below would be wasted
        // (without remotes it covers the whole history).
        if movable.is_empty() {
            return Ok(Vec::new());
        }
        // Newest `STACK_SCAN_LIMIT` unpushed commits only; `--max-count` applies before `--reverse`.
        let range = self
            .git
            .read(
                &self.root,
                [
                    "rev-list",
                    "--reverse",
                    "--topo-order",
                    &format!("--max-count={STACK_SCAN_LIMIT}"),
                    "HEAD",
                    "--not",
                    "--remotes",
                ],
            )?
            .stdout_str();
        let pos: HashMap<&str, usize> = range.split_whitespace().enumerate().map(|(i, o)| (o, i)).collect();
        let mut found: Vec<(usize, String, String)> = movable
            .into_iter()
            .filter_map(|(n, o)| pos.get(o.as_str()).map(|&i| (i, n, o)))
            .collect();
        found.sort();
        Ok(found.into_iter().map(|(_, n, o)| (n, o)).collect())
    }

    /// The stack below the current branch, oldest first.
    pub fn stack(&self) -> AppResult<Vec<StackBranch>> {
        let head = self.resolve_commit("HEAD")?;
        let members: Vec<(String, String)> = self
            .branches_in_unpushed_range()?
            .into_iter()
            .filter(|(_, oid)| *oid != head)
            .collect();
        if members.is_empty() {
            return Ok(Vec::new());
        }
        // One call for every member's upstream and subject instead of one per branch.
        let mut args = vec![
            "for-each-ref".to_string(),
            "--format=%(refname)%09%(upstream:short)%09%(upstream)%09%(contents:subject)".into(),
        ];
        args.extend(members.iter().map(|(name, _)| format!("refs/heads/{name}")));
        let info = self.git.read(&self.root, args)?.stdout_str();
        // fields: refname, upstream short, upstream full, subject
        let mut by_ref: HashMap<&str, Vec<&str>> = HashMap::new();
        for line in info.lines() {
            let f: Vec<&str> = line.splitn(4, '\t').collect();
            by_ref.insert(f[0], f);
        }
        // Tips of the distinct upstream refs, again in a single call.
        let mut upstream_refs: Vec<&str> = by_ref
            .values()
            .filter_map(|f| f.get(2).copied().filter(|s| !s.is_empty()))
            .collect();
        upstream_refs.sort_unstable();
        upstream_refs.dedup();
        let mut tips: HashMap<String, String> = HashMap::new();
        if !upstream_refs.is_empty() {
            let mut args = vec!["for-each-ref".to_string(), "--format=%(refname)%09%(objectname)".into()];
            args.extend(upstream_refs.iter().map(|s| s.to_string()));
            for line in self.git.read(&self.root, args)?.stdout_str().lines() {
                if let Some((r, o)) = line.split_once('\t') {
                    tips.insert(r.to_string(), o.to_string());
                }
            }
        }
        let mut out = Vec::new();
        for (name, oid) in members {
            let f = by_ref.get(format!("refs/heads/{name}").as_str());
            let field = |i: usize| f.and_then(|f| f.get(i).copied()).unwrap_or("");
            let upstream = Some(field(1)).filter(|s| !s.is_empty()).map(str::to_string);
            // A configured upstream whose ref is gone counts as needing a push, as before.
            let needs_push = match Some(field(2)).filter(|s| !s.is_empty()) {
                Some(full) => tips.get(full).is_none_or(|tip| *tip != oid),
                None => false,
            };
            out.push(StackBranch {
                name,
                oid,
                subject: field(3).to_string(),
                upstream,
                needs_push,
            });
        }
        Ok(out)
    }

    /// Push every branch of the stack, and the current branch, that has an upstream and differs from it.
    /// With `force` the pushes use `--force-with-lease`, which a rebased stack needs.
    pub fn push_stack(&self, force: bool, ctl: &OpControl) -> AppResult<usize> {
        let mut names: Vec<String> = self
            .stack()?
            .into_iter()
            .filter(|b| b.needs_push)
            .map(|b| b.name)
            .collect();
        if let Ok(cur) = self.git.read(&self.root, ["symbolic-ref", "--short", "-q", "HEAD"]) {
            names.push(cur.stdout_str().trim().to_string());
        }
        // remote -> refspecs
        let mut by_remote: Vec<(String, Vec<String>)> = Vec::new();
        for name in &names {
            let info = self.git.read(
                &self.root,
                [
                    "for-each-ref".to_string(),
                    "--format=%(upstream:remotename)%09%(upstream:remoteref)%09%(upstream)".into(),
                    format!("refs/heads/{name}"),
                ],
            )?;
            let line = info.stdout_str();
            let f: Vec<&str> = line.trim_end().split('\t').collect();
            if f.len() < 3 || f[0].is_empty() || f[1].is_empty() {
                continue;
            }
            let same = self
                .git
                .read(
                    &self.root,
                    ["rev-parse", "--verify", "-q", &format!("{}^{{commit}}", f[2])],
                )
                .ok()
                .zip(
                    self.git
                        .read(&self.root, ["rev-parse", "--verify", &format!("refs/heads/{name}")])
                        .ok(),
                )
                .is_some_and(|(a, b)| a.stdout_str().trim() == b.stdout_str().trim());
            if same {
                continue;
            }
            let spec = format!("refs/heads/{name}:{}", f[1]);
            match by_remote.iter_mut().find(|(r, _)| r == f[0]) {
                Some((_, v)) => v.push(spec),
                None => by_remote.push((f[0].to_string(), vec![spec])),
            }
        }
        if by_remote.is_empty() {
            return Err(AppError::InvalidArgument(
                "nothing in the stack needs pushing (or no branch has an upstream)".into(),
            ));
        }
        let mut pushed = 0;
        for (remote, specs) in by_remote {
            pushed += specs.len();
            let mut args = vec!["push".to_string(), "--progress".into()];
            if force {
                args.push("--force-with-lease".into());
            }
            args.push(remote);
            args.extend(specs);
            self.git.write_streaming(&self.root, args, ctl)?;
        }
        Ok(pushed)
    }
}
