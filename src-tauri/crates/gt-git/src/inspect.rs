//! Looking at history without changing it: blame, comparing two refs, and launching the user's difftool.

use crate::history::parse_log;
use crate::repo::{check_arg, Repo};
use gt_core::{AppError, AppResult, BlameLine, CommitEntry, CommitFile, Comparison, DiffSpec};
use std::collections::HashMap;

const LOG_FORMAT: &str = "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%D%x1f%s%x1e";
const COMPARE_COMMIT_CAP: u32 = 500;

#[derive(Default, Clone)]
struct Meta {
    author: String,
    time: u32,
    summary: String,
}

fn is_header(line: &str) -> Option<(&str, u32)> {
    let mut it = line.split(' ');
    let oid = it.next()?;
    let _orig = it.next()?;
    let fin = it.next()?.parse::<u32>().ok()?;
    let hex = oid.len() >= 40 && oid.bytes().all(|b| b.is_ascii_hexdigit());
    hex.then_some((oid, fin))
}

/// Parse `git blame --porcelain`: metadata appears once per commit, content lines start with a tab.
pub fn parse_blame(raw: &str) -> Vec<BlameLine> {
    let mut metas: HashMap<String, Meta> = HashMap::new();
    let mut out = Vec::new();
    let mut cur: Option<(String, u32)> = None;
    for line in raw.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if let Some(content) = line.strip_prefix('\t') {
            if let Some((oid, n)) = cur.take() {
                let m = metas.get(&oid).cloned().unwrap_or_default();
                out.push(BlameLine {
                    line: n,
                    oid,
                    author: m.author,
                    time: m.time,
                    summary: m.summary,
                    content: content.to_string(),
                });
            }
        } else if let Some((oid, n)) = is_header(line) {
            metas.entry(oid.to_string()).or_default();
            cur = Some((oid.to_string(), n));
        } else if let Some((oid, _)) = &cur {
            let m = metas.entry(oid.clone()).or_default();
            if let Some(v) = line.strip_prefix("author ") {
                m.author = v.to_string();
            } else if let Some(v) = line.strip_prefix("author-time ") {
                m.time = v.parse().unwrap_or(0);
            } else if let Some(v) = line.strip_prefix("summary ") {
                m.summary = v.to_string();
            }
        }
    }
    out
}

impl Repo {
    /// Who last changed each line of `path`, as of `rev` (default: the working tree).
    pub fn blame(&self, path: &str, rev: Option<&str>) -> AppResult<Vec<BlameLine>> {
        check_arg("path", path)?;
        let mut args = vec!["blame".to_string(), "--porcelain".to_string()];
        if let Some(r) = rev.filter(|r| !r.is_empty()) {
            check_arg("revision", r)?;
            args.push(r.to_string());
        }
        args.push("--".into());
        args.push(path.to_string());
        let out = self.git.read(&self.root, args)?;
        Ok(parse_blame(&out.stdout_str()))
    }

    fn commits_in(&self, range: &str) -> AppResult<Vec<CommitEntry>> {
        let out = self.git.read(
            &self.root,
            [
                "log".to_string(),
                "--topo-order".into(),
                "--decorate=short".into(),
                LOG_FORMAT.into(),
                format!("-n{COMPARE_COMMIT_CAP}"),
                range.to_string(),
            ],
        )?;
        Ok(parse_log(&out.stdout_str()))
    }

    /// What differs between two refs: commits unique to each side, and the files that differ.
    pub fn compare(&self, from: &str, to: &str) -> AppResult<Comparison> {
        let from = self.resolve_commit(from)?;
        let to = self.resolve_commit(to)?;
        let out = self.git.read(
            &self.root,
            [
                "diff",
                "--name-status",
                "-z",
                "--no-renames",
                from.as_str(),
                to.as_str(),
            ],
        )?;
        let s = out.stdout_str();
        let mut it = s.split('\0').filter(|x| !x.is_empty());
        let mut files = Vec::new();
        while let (Some(status), Some(path)) = (it.next(), it.next()) {
            files.push(CommitFile {
                path: path.to_string(),
                status: status.to_string(),
                additions: None,
                deletions: None,
            });
        }
        Ok(Comparison {
            only_from: self.commits_in(&format!("{to}..{from}"))?,
            only_to: self.commits_in(&format!("{from}..{to}"))?,
            from,
            to,
            files,
        })
    }

    /// Open the file's diff in the tool configured as `diff.tool` (or `merge.tool`). The tool runs on its
    /// own; this returns as soon as it has started.
    pub fn difftool(&self, spec: &DiffSpec) -> AppResult<()> {
        let configured = |key: &str| {
            self.git
                .read(&self.root, ["config", "--get", key])
                .map(|o| !o.stdout_str().trim().is_empty())
                .unwrap_or(false)
        };
        if !configured("diff.tool") && !configured("merge.tool") {
            return Err(AppError::InvalidArgument(
                "no diff tool is configured; set one with: git config --global diff.tool <name> (for example vscode, meld, bc)".into(),
            ));
        }
        let mut args: Vec<String> = vec!["difftool".into(), "--no-prompt".into()];
        let path = match spec {
            DiffSpec::Unstaged { path } => path,
            DiffSpec::Staged { path } => {
                args.push("--cached".into());
                path
            }
            DiffSpec::Commit { oid, path } => {
                let oid = self.resolve_commit(oid)?;
                // The root commit has no parent: compare against the empty tree.
                let before = match self.first_parent(&oid) {
                    Some(p) => p,
                    None => self
                        .git
                        .write_stdin(&self.root, ["hash-object", "-t", "tree", "--stdin"], b"")?
                        .stdout_str()
                        .trim()
                        .to_string(),
                };
                args.extend([before, oid]);
                path
            }
            DiffSpec::Compare { from, to, path } => {
                check_arg("ref", from)?;
                check_arg("ref", to)?;
                args.extend([from.clone(), to.clone()]);
                path
            }
        };
        check_arg("path", path)?;
        args.push("--".into());
        args.push(path.clone());
        self.git.spawn_detached(&self.root, args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_porcelain_blame() {
        let a = "a".repeat(40);
        let b = "b".repeat(40);
        let raw = format!(
            "{a} 1 1 2\nauthor Ann\nauthor-mail <a@x>\nauthor-time 100\nsummary first\nfilename f\n\tone\n{a} 2 2\n\ttwo\n{b} 1 3 1\nauthor Bob\nauthor-time 200\nsummary second\nfilename f\n\tthree\n"
        );
        let l = parse_blame(&raw);
        assert_eq!(l.len(), 3);
        assert_eq!(
            (l[0].line, l[0].author.as_str(), l[0].content.as_str()),
            (1, "Ann", "one")
        );
        assert_eq!(
            (l[1].author.as_str(), l[1].summary.as_str(), l[1].time),
            ("Ann", "first", 100)
        );
        assert_eq!((l[2].oid.as_str(), l[2].author.as_str()), (b.as_str(), "Bob"));
    }
}
