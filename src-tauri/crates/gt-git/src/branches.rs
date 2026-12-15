use crate::repo::{check_arg, Repo};
use gt_core::{AppError, AppResult, BranchEntry, OrphanBranch};
use std::collections::HashSet;

const FORMAT: &str = "--format=%(HEAD)%1f%(refname)%1f%(refname:short)%1f%(upstream:short)%1f%(upstream:track,nobracket)%1f%(contents:subject)%1f%(committerdate:unix)";

fn parse_track(t: &str) -> (u32, u32, bool) {
    let (mut ahead, mut behind, mut gone) = (0, 0, false);
    for part in t.split(',') {
        let part = part.trim();
        if part == "gone" {
            gone = true;
        } else if let Some(n) = part.strip_prefix("ahead ") {
            ahead = n.parse().unwrap_or(0);
        } else if let Some(n) = part.strip_prefix("behind ") {
            behind = n.parse().unwrap_or(0);
        }
    }
    (ahead, behind, gone)
}

/// Newest-first names from `checkout: moving from A to B` reflog subjects: the order a branch was last switched to or from.
fn checkout_recency(reflog: &str) -> Vec<String> {
    let mut seen = Vec::new();
    for line in reflog.lines() {
        let Some(rest) = line.strip_prefix("checkout: moving from ") else {
            continue;
        };
        let Some((from, to)) = rest.split_once(" to ") else {
            continue;
        };
        for n in [to.trim(), from.trim()] {
            if !seen.iter().any(|s| s == n) {
                seen.push(n.to_string());
            }
        }
    }
    seen
}

/// Most recently active first, like lazygit: local branches by last checkout, then by last commit; remote ones by last commit.
fn sort_by_activity(v: &mut [(BranchEntry, i64)], recent: &[String]) {
    let rank = |b: &BranchEntry| {
        if b.remote {
            usize::MAX
        } else {
            recent.iter().position(|n| *n == b.name).unwrap_or(usize::MAX - 1)
        }
    };
    v.sort_by(|(a, ta), (b, tb)| {
        (!a.current)
            .cmp(&!b.current)
            .then(rank(a).cmp(&rank(b)))
            .then(tb.cmp(ta))
    });
}

const LOCAL_FORMAT: &str =
    "--format=%(refname)%1f%(objectname)%1f%(upstream)%1f%(worktreepath)%1f%(contents:subject)%1f%(committerdate:unix)";

/// Local branches from `LOCAL_FORMAT` lines that no remote has: neither their upstream nor a branch of the
/// same name. Checked-out branches (here or in another worktree) are left out, since git will not delete them.
/// `unpushed` is left at zero.
fn parse_orphans(raw: &str, remotes: &[&str], tracking: &HashSet<&str>) -> Vec<OrphanBranch> {
    raw.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\x1f').collect();
            let [full, oid, upstream, worktree, subject, time] = f[..] else {
                return None;
            };
            let name = full.strip_prefix("refs/heads/")?;
            let remote_upstream = upstream.starts_with("refs/remotes/");
            let in_remote = (remote_upstream && tracking.contains(upstream))
                || remotes
                    .iter()
                    .any(|r| tracking.contains(format!("refs/remotes/{r}/{name}").as_str()));
            (worktree.is_empty() && !in_remote).then(|| OrphanBranch {
                name: name.to_string(),
                oid: oid.to_string(),
                gone: remote_upstream,
                unpushed: 0,
                subject: subject.to_string(),
                time: time.trim().parse().unwrap_or(0),
            })
        })
        .collect()
}

pub fn parse(raw: &str) -> Vec<BranchEntry> {
    parse_timed(raw).into_iter().map(|(b, _)| b).collect()
}

fn parse_timed(raw: &str) -> Vec<(BranchEntry, i64)> {
    let mut v = Vec::new();
    for line in raw.lines() {
        let f: Vec<&str> = line.split('\x1f').collect();
        if f.len() < 6 {
            continue;
        }
        let full = f[1];
        // `refs/remotes/<remote>/HEAD` is a symbolic pointer, not a branch.
        if full.starts_with("refs/remotes/") && full.ends_with("/HEAD") {
            continue;
        }
        let (ahead, behind, gone) = parse_track(f[4]);
        let time = f.get(6).and_then(|t| t.trim().parse().ok()).unwrap_or(0);
        v.push((
            BranchEntry {
                name: f[2].to_string(),
                remote: full.starts_with("refs/remotes/"),
                current: f[0] == "*",
                upstream: (!f[3].is_empty()).then(|| f[3].to_string()),
                ahead,
                behind,
                gone,
                subject: f[5].to_string(),
            },
            time,
        ));
    }
    v
}

impl Repo {
    pub fn branches(&self) -> AppResult<Vec<BranchEntry>> {
        // Both commands run at once, so the list costs one process start-up of waiting instead of two.
        let (out, recent) = std::thread::scope(|s| {
            let recent = s.spawn(|| {
                self.git
                    .read(&self.root, ["reflog", "-n", "1000", "--format=%gs"])
                    .map(|o| checkout_recency(&o.stdout_str()))
                    .unwrap_or_default()
            });
            let out = self
                .git
                .read(&self.root, ["for-each-ref", FORMAT, "refs/heads", "refs/remotes"]);
            (out, recent.join().unwrap_or_default())
        });
        let mut v = parse_timed(&out?.stdout_str());
        sort_by_activity(&mut v, &recent);
        Ok(v.into_iter().map(|(b, _)| b).collect())
    }

    /// Local branches that exist on no remote, newest first. Empty when the repository has no remote,
    /// where every branch would otherwise qualify. Reads the remote-tracking refs, so it is as fresh as the last fetch.
    pub fn orphan_branches(&self) -> AppResult<Vec<OrphanBranch>> {
        let remotes = self.git.read(&self.root, ["remote"])?.stdout_str();
        let remotes: Vec<&str> = remotes.lines().filter(|l| !l.is_empty()).collect();
        if remotes.is_empty() {
            return Ok(Vec::new());
        }
        let tracking = self
            .git
            .read(&self.root, ["for-each-ref", "--format=%(refname)", "refs/remotes"])?
            .stdout_str();
        let locals = self.git.read(
            &self.root,
            ["for-each-ref", "--sort=-committerdate", LOCAL_FORMAT, "refs/heads"],
        )?;
        let mut v = parse_orphans(&locals.stdout_str(), &remotes, &tracking.lines().collect());
        for b in &mut v {
            let full = format!("refs/heads/{}", b.name);
            let count = self.git.read(
                &self.root,
                ["rev-list", "--count", full.as_str(), "--not", "--remotes", "--"],
            )?;
            b.unpushed = count.stdout_str().trim().parse().unwrap_or(0);
        }
        Ok(v)
    }

    /// Force-delete several local branches. Git deletes every one it can and reports the rest as an error.
    pub fn delete_branches(&self, names: &[String]) -> AppResult<()> {
        if names.is_empty() {
            return Ok(());
        }
        for n in names {
            check_arg("branch", n)?;
        }
        let args = ["branch", "-D"].into_iter().chain(names.iter().map(String::as_str));
        self.git.write(&self.root, args).map(|_| ())
    }

    /// Switch to a local branch, or create a tracking branch from a remote one.
    pub fn checkout(&self, name: &str, remote: bool) -> AppResult<()> {
        check_arg("branch", name)?;
        // A full commit id (History's "Checkout") has no branch to switch to: detach onto it.
        let is_oid = name.len() >= 40 && name.bytes().all(|b| b.is_ascii_hexdigit());
        let args: Vec<&str> = if remote {
            vec!["switch", "--track", name]
        } else if is_oid {
            vec!["switch", "--detach", name]
        } else {
            vec!["switch", name]
        };
        self.git.write(&self.root, args).map(|_| ())
    }

    /// Stash local changes (including untracked files), switch, then re-apply the stash.
    /// If the switch fails the stash is restored. If re-applying conflicts, the stash is kept.
    pub fn checkout_autostash(&self, name: &str, remote: bool) -> AppResult<()> {
        check_arg("branch", name)?;
        let top = |r: &Repo| {
            r.git
                .read(&r.root, ["rev-parse", "-q", "--verify", "refs/stash"])
                .map(|o| o.stdout_str())
                .ok()
        };
        let before = top(self);
        self.git.write(
            &self.root,
            [
                "stash",
                "push",
                "--include-untracked",
                "-m",
                &format!("{} autostash", gt_core::brand::DISPLAY_NAME),
            ],
        )?;
        // Nothing to stash (or git declined): never pop a stash we did not create.
        let stashed = top(self) != before;
        if let Err(e) = self.checkout(name, remote) {
            if stashed {
                let _ = self.git.write(&self.root, ["stash", "pop"]);
            }
            return Err(e);
        }
        if stashed {
            self.git.write(&self.root, ["stash", "pop"]).map_err(|e| {
                AppError::Conflict(format!(
                    "switched to {name}, but re-applying your changes failed; they remain in the stash. {e}"
                ))
            })?;
        }
        Ok(())
    }

    pub fn create_branch(&self, name: &str, start: Option<&str>, checkout: bool) -> AppResult<()> {
        check_arg("branch", name)?;
        let mut args = if checkout {
            vec!["switch", "-c", name]
        } else {
            vec!["branch", name]
        };
        if let Some(s) = start {
            check_arg("start point", s)?;
            args.push(s);
        }
        self.git.write(&self.root, args).map(|_| ())
    }

    pub fn delete_branch(&self, name: &str, force: bool) -> AppResult<()> {
        check_arg("branch", name)?;
        self.git
            .write(&self.root, ["branch", if force { "-D" } else { "-d" }, name])
            .map(|_| ())
    }

    /// The branch checked out before the current one (`@{-1}`), if the reflog still knows it.
    pub fn previous_branch(&self) -> AppResult<Option<String>> {
        let Ok(out) = self.git.read(&self.root, ["rev-parse", "--abbrev-ref", "@{-1}"]) else {
            return Ok(None);
        };
        let name = out.stdout_str().trim().to_string();
        Ok((!name.is_empty() && name != "@{-1}").then_some(name))
    }

    /// Track `upstream` (a remote-tracking branch such as `origin/main`) from `branch`, or stop tracking when `None`.
    pub fn set_upstream(&self, branch: &str, upstream: Option<&str>) -> AppResult<()> {
        check_arg("branch", branch)?;
        match upstream {
            Some(up) => {
                check_arg("upstream", up)?;
                let flag = format!("--set-upstream-to={up}");
                self.git
                    .write(&self.root, ["branch", flag.as_str(), branch])
                    .map(|_| ())
            }
            None => self
                .git
                .write(&self.root, ["branch", "--unset-upstream", branch])
                .map(|_| ()),
        }
    }

    pub fn rename_branch(&self, old: &str, new: &str) -> AppResult<()> {
        check_arg("branch", old)?;
        check_arg("branch", new)?;
        self.git.write(&self.root, ["branch", "-m", old, new]).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tracking_info() {
        let raw = "*\x1frefs/heads/main\x1fmain\x1forigin/main\x1fahead 2, behind 1\x1fsubj\n \x1frefs/heads/x\x1fx\x1f\x1f\x1fother\n \x1frefs/remotes/origin/HEAD\x1forigin\x1f\x1f\x1f\x1f\n \x1frefs/remotes/origin/main\x1forigin/main\x1f\x1f\x1f\x1fs\n";
        let b = parse(raw);
        assert_eq!(b.len(), 3);
        assert!(b[0].current && b[0].ahead == 2 && b[0].behind == 1);
        assert_eq!(b[1].upstream, None);
        assert!(b[2].remote);
    }

    #[test]
    fn sorts_by_recent_checkout_then_commit_date() {
        let raw = " \x1frefs/heads/old\x1fold\x1f\x1f\x1f\x1f100\n \x1frefs/heads/new\x1fnew\x1f\x1f\x1f\x1f300\n \x1frefs/heads/hop\x1fhop\x1f\x1f\x1f\x1f50\n*\x1frefs/heads/main\x1fmain\x1f\x1f\x1f\x1f10\n \x1frefs/remotes/origin/a\x1forigin/a\x1f\x1f\x1f\x1f5\n \x1frefs/remotes/origin/b\x1forigin/b\x1f\x1f\x1f\x1f9\n";
        let mut v = parse_timed(raw);
        let recent =
            checkout_recency("checkout: moving from main to hop\ncommit: x\ncheckout: moving from old to main\n");
        sort_by_activity(&mut v, &recent);
        let names: Vec<_> = v.iter().map(|(b, _)| b.name.as_str()).collect();
        assert_eq!(names, ["main", "hop", "old", "new", "origin/b", "origin/a"]);
    }

    #[test]
    fn gone_upstream() {
        assert_eq!(parse_track("gone"), (0, 0, true));
    }
}
