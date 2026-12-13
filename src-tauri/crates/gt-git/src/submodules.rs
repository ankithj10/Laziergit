//! Submodules: list with state, add, init/update, sync, and remove.

use crate::remote::check_url;
use crate::repo::{check_arg, Repo};
use gt_core::{AppError, AppResult, Submodule};
use std::collections::HashMap;

/// `(name, path, url, branch)` from `git config -f .gitmodules -z --get-regexp ...` output.
pub fn parse_gitmodules(raw: &str) -> Vec<(String, String, String, Option<String>)> {
    let mut by_name: Vec<(String, HashMap<String, String>)> = Vec::new();
    for rec in raw.split('\0').filter(|r| !r.is_empty()) {
        let (key, value) = rec.split_once('\n').unwrap_or((rec, ""));
        let Some(rest) = key.strip_prefix("submodule.") else {
            continue;
        };
        let Some((name, prop)) = rest.rsplit_once('.') else {
            continue;
        };
        match by_name.iter_mut().find(|(n, _)| n == name) {
            Some((_, m)) => {
                m.insert(prop.to_string(), value.to_string());
            }
            None => by_name.push((name.to_string(), HashMap::from([(prop.to_string(), value.to_string())]))),
        }
    }
    by_name
        .into_iter()
        .filter_map(|(name, mut m)| {
            Some((
                name,
                m.remove("path")?,
                m.remove("url").unwrap_or_default(),
                m.remove("branch"),
            ))
        })
        .collect()
}

/// `git submodule status` lines: `<flag><sha> <path>[ (<describe>)]`, flag one of ` -+U`.
pub fn parse_status(raw: &str) -> HashMap<String, (char, String, String)> {
    let mut out = HashMap::new();
    for line in raw.lines() {
        let mut chars = line.chars();
        let Some(flag) = chars.next() else { continue };
        let rest = chars.as_str();
        let Some((sha, tail)) = rest.split_once(' ') else {
            continue;
        };
        let (path, describe) = match tail.strip_suffix(')').and_then(|t| t.rsplit_once(" (")) {
            Some((p, d)) => (p, d),
            None => (tail, ""),
        };
        out.insert(path.to_string(), (flag, sha.to_string(), describe.to_string()));
    }
    out
}

impl Repo {
    pub fn submodules(&self) -> AppResult<Vec<Submodule>> {
        if !self.root.join(".gitmodules").is_file() {
            return Ok(Vec::new());
        }
        // Exits non-zero when the file has no submodule entries (for example after the last one was removed).
        let Ok(cfg) = self.git.read(
            &self.root,
            [
                "config",
                "-f",
                ".gitmodules",
                "-z",
                "--get-regexp",
                r"^submodule\..*\.(path|url|branch)$",
            ],
        ) else {
            return Ok(Vec::new());
        };
        let status = parse_status(&self.git.read(&self.root, ["submodule", "status"])?.stdout_str());
        let mut out = Vec::new();
        for (name, path, url, branch) in parse_gitmodules(&cfg.stdout_str()) {
            let Some((flag, oid, describe)) = status.get(&path).cloned() else {
                continue;
            };
            let state = match flag {
                '-' => "uninitialized",
                '+' => "moved",
                'U' => "conflict",
                _ => "clean",
            };
            let dirty = flag != '-'
                && self
                    .git
                    .read(&self.root.join(&path), ["status", "--porcelain"])
                    .map(|o| !o.stdout_str().trim().is_empty())
                    .unwrap_or(false);
            out.push(Submodule {
                name,
                path,
                url,
                branch,
                oid,
                state: state.into(),
                dirty,
                describe,
            });
        }
        Ok(out)
    }

    pub fn add_submodule(&self, url: &str, path: &str, branch: Option<&str>) -> AppResult<()> {
        check_url(url)?;
        check_arg("path", path)?;
        let mut args = vec!["submodule".to_string(), "add".into()];
        if let Some(b) = branch.filter(|b| !b.is_empty()) {
            check_arg("branch", b)?;
            args.extend(["-b".into(), b.into()]);
        }
        args.extend(["--".to_string(), url.into(), path.into()]);
        self.git.write(&self.root, args).map(|_| ())
    }

    /// Initialise and check out submodules at the commits the superproject records; with `remote`, move
    /// them to the tip of their tracked branch instead. `path` limits it to one submodule.
    pub fn update_submodules(&self, path: Option<&str>, remote: bool) -> AppResult<()> {
        let mut args = vec![
            "submodule".to_string(),
            "update".into(),
            "--init".into(),
            "--recursive".into(),
        ];
        if remote {
            args.push("--remote".into());
        }
        if let Some(p) = path {
            check_arg("path", p)?;
            args.extend(["--".to_string(), p.into()]);
        }
        self.git.write(&self.root, args).map(|_| ())
    }

    /// Re-read `.gitmodules` URLs into the local config.
    pub fn sync_submodules(&self) -> AppResult<()> {
        self.git
            .write(&self.root, ["submodule", "sync", "--recursive"])
            .map(|_| ())
    }

    /// Fully remove a submodule: deinit, delete from the index and `.gitmodules`, drop its stored git dir.
    pub fn remove_submodule(&self, path: &str) -> AppResult<()> {
        check_arg("path", path)?;
        let sm = self
            .submodules()?
            .into_iter()
            .find(|s| s.path == path)
            .ok_or_else(|| AppError::InvalidArgument(format!("not a submodule: {path}")))?;
        self.git.write(&self.root, ["submodule", "deinit", "-f", "--", path])?;
        self.git.write(&self.root, ["rm", "-f", "--", path])?;
        // The module's git dir lives under .git/modules/<name>; keep a name with `..` out of a path join.
        if !sm.name.split(['/', '\\']).any(|p| p == ".." || p.is_empty()) {
            if let Ok(out) = self.git.read(&self.root, ["rev-parse", "--git-common-dir"]) {
                let dir = self.root.join(out.stdout_str().trim()).join("modules").join(&sm.name);
                let _ = std::fs::remove_dir_all(dir);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gitmodules_with_dotted_names() {
        let raw = "submodule.lib.core.path\nvendor/core\0submodule.lib.core.url\nhttps://x/core.git\0submodule.lib.core.branch\ndev\0submodule.b.path\nb\0";
        let m = parse_gitmodules(raw);
        assert_eq!(
            m[0],
            (
                "lib.core".into(),
                "vendor/core".into(),
                "https://x/core.git".into(),
                Some("dev".into())
            )
        );
        assert_eq!(m[1], ("b".into(), "b".into(), String::new(), None));
    }

    #[test]
    fn parses_status_flags_and_spaced_paths() {
        let raw = "-aaaa vendor/one\n bbbb my lib (v1.0-3-gbbbb)\n+cccc two (heads/main)\nUdddd three\n";
        let s = parse_status(raw);
        assert_eq!(s["vendor/one"], ('-', "aaaa".into(), String::new()));
        assert_eq!(s["my lib"], (' ', "bbbb".into(), "v1.0-3-gbbbb".into()));
        assert_eq!(s["two"].0, '+');
        assert_eq!(s["three"].0, 'U');
    }
}
