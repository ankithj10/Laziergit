use crate::repo::{check_arg, Repo};
use crate::runner::{redact, OpControl};
use gt_core::{AppError, AppResult, RemoteEntry, RemoteTag};

/// Reject URLs that select a remote-helper transport (`ext::`, `fd::`...), which can run commands.
pub(crate) fn check_url(url: &str) -> AppResult<()> {
    check_arg("url", url)?;
    let helper = url
        .find("::")
        .is_some_and(|i| url[..i].chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)));
    if helper {
        return Err(AppError::InvalidArgument(
            "remote-helper URLs (scheme::) are not allowed".into(),
        ));
    }
    Ok(())
}

fn check_tag(tag: &str) -> AppResult<()> {
    check_arg("tag", tag)?;
    if tag.contains(':') || tag.contains(char::is_whitespace) {
        return Err(AppError::InvalidArgument(format!("invalid tag: {tag:?}")));
    }
    Ok(())
}

pub fn parse_remotes(raw: &str) -> Vec<RemoteEntry> {
    let mut v: Vec<RemoteEntry> = Vec::new();
    for line in raw.lines() {
        let Some((name, rest)) = line.split_once('\t') else {
            continue;
        };
        let Some((url, kind)) = rest.rsplit_once(' ') else {
            continue;
        };
        let url = redact(url);
        let i = match v.iter().position(|r| r.name == name) {
            Some(i) => i,
            None => {
                v.push(RemoteEntry {
                    name: name.to_string(),
                    ..Default::default()
                });
                v.len() - 1
            }
        };
        match kind {
            "(fetch)" => v[i].fetch_url = url,
            "(push)" => v[i].push_url = url,
            _ => {}
        }
    }
    v
}

pub fn parse_ls_remote(raw: &str) -> Vec<RemoteTag> {
    raw.lines()
        .filter_map(|l| {
            let (oid, r) = l.split_once('\t')?;
            Some(RemoteTag {
                name: r.strip_prefix("refs/tags/")?.to_string(),
                oid: oid.to_string(),
            })
        })
        .collect()
}

impl Repo {
    pub fn fetch(&self) -> AppResult<()> {
        self.fetch_with(&OpControl::default())
    }

    pub fn fetch_with(&self, ctl: &OpControl) -> AppResult<()> {
        self.git
            .write_streaming(&self.root, ["fetch", "--all", "--prune", "--progress"], ctl)
            .map(|_| ())
    }

    /// Plain `git pull`, honouring the user's `pull.rebase` / `pull.ff` configuration.
    pub fn pull(&self) -> AppResult<()> {
        self.pull_with(&OpControl::default())
    }

    pub fn pull_with(&self, ctl: &OpControl) -> AppResult<()> {
        self.pull_using(None, ctl)
    }

    /// Pull with an explicit strategy (`ff-only`, `rebase` or `merge`), for when the configured default
    /// cannot reconcile diverged branches. `None` keeps the user's configuration.
    pub fn pull_using(&self, strategy: Option<&str>, ctl: &OpControl) -> AppResult<()> {
        let mut args = vec!["pull", "--progress"];
        match strategy {
            None => {}
            Some("ff-only") => args.push("--ff-only"),
            Some("rebase") => args.push("--rebase"),
            Some("merge") => args.push("--no-rebase"),
            Some(other) => return Err(AppError::InvalidArgument(format!("unknown pull strategy: {other}"))),
        }
        self.git.write_streaming(&self.root, args, ctl).map(|_| ())
    }

    /// Push the current branch. Sets the upstream on first push. `force` uses `--force-with-lease`.
    pub fn push(&self, force: bool) -> AppResult<()> {
        self.push_with(force, &OpControl::default())
    }

    pub fn push_with(&self, force: bool, ctl: &OpControl) -> AppResult<()> {
        let mut args: Vec<String> = vec!["push".into(), "--progress".into()];
        if force {
            args.push("--force-with-lease".into());
        }
        if self.status()?.branch.upstream.is_none() {
            let remotes = self.git.read(&self.root, ["remote"])?.stdout_str();
            let remote = if remotes.lines().any(|l| l == "origin") {
                "origin"
            } else {
                remotes
                    .lines()
                    .find(|l| !l.is_empty())
                    .ok_or_else(|| AppError::InvalidArgument("no remote configured".into()))?
            };
            args.extend(["--set-upstream".into(), remote.to_string(), "HEAD".into()]);
        }
        self.git.write_streaming(&self.root, args, ctl).map(|_| ())
    }

    // ---- remotes ----

    pub fn remotes(&self) -> AppResult<Vec<RemoteEntry>> {
        Ok(parse_remotes(
            &self.git.read(&self.root, ["remote", "-v"])?.stdout_str(),
        ))
    }

    pub fn add_remote(&self, name: &str, url: &str) -> AppResult<()> {
        check_arg("remote", name)?;
        check_url(url)?;
        self.git.write(&self.root, ["remote", "add", name, url]).map(|_| ())
    }

    pub fn remove_remote(&self, name: &str) -> AppResult<()> {
        check_arg("remote", name)?;
        self.git.write(&self.root, ["remote", "remove", name]).map(|_| ())
    }

    pub fn rename_remote(&self, old: &str, new: &str) -> AppResult<()> {
        check_arg("remote", old)?;
        check_arg("remote", new)?;
        self.git.write(&self.root, ["remote", "rename", old, new]).map(|_| ())
    }

    pub fn set_remote_url(&self, name: &str, url: &str) -> AppResult<()> {
        check_arg("remote", name)?;
        check_url(url)?;
        self.git.write(&self.root, ["remote", "set-url", name, url]).map(|_| ())
    }

    /// Fetch one remote, including its tags.
    pub fn fetch_remote_with(&self, name: &str, ctl: &OpControl) -> AppResult<()> {
        check_arg("remote", name)?;
        self.git
            .write_streaming(&self.root, ["fetch", "--prune", "--tags", "--progress", name], ctl)
            .map(|_| ())
    }

    // ---- remote tags (network: they may prompt for credentials through the askpass bridge) ----

    pub fn remote_tags(&self, remote: &str, ctl: &OpControl) -> AppResult<Vec<RemoteTag>> {
        check_arg("remote", remote)?;
        let out = self
            .git
            .write_streaming(&self.root, ["ls-remote", "--tags", "--refs", remote], ctl)?;
        Ok(parse_ls_remote(&out.stdout_str()))
    }

    pub fn push_tag(&self, remote: &str, tag: &str, ctl: &OpControl) -> AppResult<()> {
        check_arg("remote", remote)?;
        check_tag(tag)?;
        let spec = format!("refs/tags/{tag}");
        self.git
            .write_streaming(&self.root, ["push", "--progress", remote, spec.as_str()], ctl)
            .map(|_| ())
    }

    /// Delete a branch on its remote. `full` is the remote-tracking name as listed (`origin/feature/x`).
    pub fn delete_remote_branch(&self, full: &str, ctl: &OpControl) -> AppResult<()> {
        check_arg("branch", full)?;
        // Remote names may contain `/`: take the longest configured remote that prefixes the name.
        let remotes = self.remotes()?;
        let (remote, branch) = remotes
            .iter()
            .filter_map(|r| full.strip_prefix(&format!("{}/", r.name)).map(|b| (r.name.as_str(), b)))
            .max_by_key(|(r, _)| r.len())
            .ok_or_else(|| AppError::InvalidArgument(format!("not a remote branch: {full}")))?;
        check_arg("branch", branch)?;
        if branch.contains(':') || branch.contains(char::is_whitespace) {
            return Err(AppError::InvalidArgument(format!("invalid branch: {branch:?}")));
        }
        self.git
            .write_streaming(&self.root, ["push", "--progress", "--delete", remote, branch], ctl)
            .map(|_| ())
    }

    pub fn delete_remote_tag(&self, remote: &str, tag: &str, ctl: &OpControl) -> AppResult<()> {
        check_arg("remote", remote)?;
        check_tag(tag)?;
        let spec = format!("refs/tags/{tag}");
        self.git
            .write_streaming(
                &self.root,
                ["push", "--progress", "--delete", remote, spec.as_str()],
                ctl,
            )
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_remote_listing_and_masks_credentials() {
        let r = parse_remotes(
            "origin\thttps://me:tok@h.com/a.git (fetch)\norigin\tgit@h.com:a.git (push)\nup\t/srv/up (fetch)\n",
        );
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].fetch_url, "https://***@h.com/a.git");
        assert_eq!(r[0].push_url, "git@h.com:a.git");
        assert_eq!(r[1].push_url, "");
    }

    #[test]
    fn parses_ls_remote_tags() {
        let t = parse_ls_remote("abc\trefs/tags/v1\ndef\trefs/heads/main\n");
        assert_eq!(
            t,
            vec![RemoteTag {
                name: "v1".into(),
                oid: "abc".into()
            }]
        );
    }

    #[test]
    fn rejects_helper_transports_and_bad_tags() {
        assert!(check_url("ext::sh -c evil").is_err());
        assert!(check_url("fd::3").is_err());
        assert!(check_url("-oProxyCommand=x").is_err());
        assert!(check_url("https://h.com/a.git").is_ok());
        assert!(check_url("C:\\repos\\a").is_ok());
        assert!(check_tag("v1.0").is_ok());
        assert!(check_tag("a:b").is_err());
    }
}
