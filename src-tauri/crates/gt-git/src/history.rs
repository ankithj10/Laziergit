use crate::diff;
use crate::repo::{check_arg, Repo};
use gt_core::{brand, AppError, AppResult, ChangeKind, CommitEntry, CommitFile, DiffOptions, DiffSpec, FileDiff};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LOG_FORMAT: &str = "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%D%x1f%s%x1e";

pub fn parse_log(raw: &str) -> Vec<CommitEntry> {
    raw.split('\x1e')
        .filter_map(|rec| {
            let rec = rec.trim_start_matches('\n');
            let f: Vec<&str> = rec.split('\x1f').collect();
            if f.len() < 7 || f[0].is_empty() {
                return None;
            }
            Some(CommitEntry {
                oid: f[0].to_string(),
                parents: f[1].split_whitespace().map(str::to_string).collect(),
                author: f[2].to_string(),
                email: f[3].to_string(),
                time: f[4].parse().unwrap_or(0),
                refs: f[5].split(", ").filter(|s| !s.is_empty()).map(str::to_string).collect(),
                subject: f[6].to_string(),
            })
        })
        .collect()
}

fn is_unborn(e: &AppError) -> bool {
    matches!(e, AppError::Unknown(m) if m.contains("does not have any commits"))
}

/// A first page slower than this means `--topo-order` is walking a large history.
const SLOW_FIRST_PAGE: Duration = Duration::from_millis(400);

/// Repositories already checked for a commit-graph this session, so a slow page never spawns it twice.
static COMMIT_GRAPH_TRIED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

impl Repo {
    /// `--topo-order` has to walk the whole history before it can emit a commit, unless the repository has a
    /// commit-graph file (generation numbers let git stop early). Write one in the background when the first
    /// page was slow and none exists. Best effort: any failure just leaves paging as slow as it was.
    fn ensure_commit_graph(&self) {
        {
            let mut tried = COMMIT_GRAPH_TRIED.lock().unwrap_or_else(|e| e.into_inner());
            if tried.contains(&self.root) {
                return;
            }
            tried.push(self.root.clone());
        }
        let (git, root) = (self.git.clone(), self.root.clone());
        std::thread::spawn(move || {
            let has = |rel: &str| {
                git.read(&root, ["rev-parse", "--git-path", rel])
                    .ok()
                    .map(|o| root.join(o.stdout_str().trim()))
                    .is_some_and(|p| p.exists())
            };
            if has("objects/info/commit-graph") || has("objects/info/commit-graphs") {
                return;
            }
            let _ = git.write(&root, ["commit-graph", "write", "--reachable"]);
        });
    }
}

impl Repo {
    /// One page of history, newest first. `search` matches message text (fixed string, case-insensitive).
    pub fn log_page(&self, skip: u32, count: u32, search: Option<&str>) -> AppResult<Vec<CommitEntry>> {
        self.log_page_filtered(skip, count, search, None, None)
    }

    /// Like [`Repo::log_page`], optionally limited to commits that touch `path` (a file or directory)
    /// and to the history of `rev` (a branch or any ref) instead of every ref. `rev` is only read, never checked out.
    pub fn log_page_filtered(
        &self,
        skip: u32,
        count: u32,
        search: Option<&str>,
        path: Option<&str>,
        rev: Option<&str>,
    ) -> AppResult<Vec<CommitEntry>> {
        let mut args: Vec<String> = vec![
            "log".into(),
            "--topo-order".into(),
            "--decorate=short".into(),
            LOG_FORMAT.into(),
            format!("--skip={skip}"),
            format!("-n{}", count.clamp(1, 2000)),
        ];
        if let Some(s) = search.filter(|s| !s.is_empty()) {
            args.extend(["-i".into(), "--fixed-strings".into(), format!("--grep={s}")]);
        }
        if let Some(r) = rev.filter(|r| !r.is_empty()) {
            check_arg("ref", r)?;
            args.push(r.to_string());
        } else {
            // Every branch, tag and HEAD, but not our safety nets: backup refs and stash commits are
            // reachable from nowhere else and would show up as stray, unlabeled commits.
            args.push(format!("--exclude={}*", brand::BACKUP_REF_NAMESPACE));
            args.push("--exclude=refs/stash".into());
            args.push("--exclude=refs/bisect/*".into());
            args.push("--all".into());
        }
        if let Some(p) = path.filter(|p| !p.is_empty()) {
            check_arg("path", p)?;
            args.extend(["--".into(), p.to_string()]);
        }
        let started = Instant::now();
        let result = self.git.read(&self.root, args);
        if skip == 0
            && search.is_none_or(str::is_empty)
            && path.is_none_or(str::is_empty)
            && started.elapsed() > SLOW_FIRST_PAGE
        {
            self.ensure_commit_graph();
        }
        match result {
            Ok(o) => Ok(parse_log(&o.stdout_str())),
            Err(e) if is_unborn(&e) => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    pub fn commit_files(&self, oid: &str) -> AppResult<Vec<CommitFile>> {
        check_arg("commit", oid)?;
        let out = self.git.read(
            &self.root,
            [
                "diff-tree",
                "--no-commit-id",
                "--name-status",
                "-r",
                "-z",
                "--root",
                "--no-renames",
                oid,
            ],
        )?;
        let s = out.stdout_str();
        let mut it = s.split('\0').filter(|x| !x.is_empty());
        let mut v = Vec::new();
        while let (Some(status), Some(path)) = (it.next(), it.next()) {
            v.push(CommitFile {
                path: path.to_string(),
                status: status.to_string(),
                additions: None,
                deletions: None,
            });
        }
        // Line counts only label the file list, so a failure here leaves them blank.
        if let Ok(out) = self.git.read(
            &self.root,
            [
                "diff-tree",
                "--no-commit-id",
                "--numstat",
                "-r",
                "-z",
                "--root",
                "--no-renames",
                oid,
            ],
        ) {
            let s = out.stdout_str();
            let counts: std::collections::HashMap<&str, (&str, &str)> = s
                .split('\0')
                .filter_map(|rec| {
                    let mut f = rec.splitn(3, '\t');
                    let (add, del, path) = (f.next()?, f.next()?, f.next()?);
                    Some((path, (add, del)))
                })
                .collect();
            for file in &mut v {
                if let Some((add, del)) = counts.get(file.path.as_str()) {
                    file.additions = add.parse().ok();
                    file.deletions = del.parse().ok();
                }
            }
        }
        Ok(v)
    }

    pub fn diff(&self, spec: &DiffSpec) -> AppResult<FileDiff> {
        self.diff_with(spec, &DiffOptions::default())
    }

    pub fn diff_with(&self, spec: &DiffSpec, opts: &DiffOptions) -> AppResult<FileDiff> {
        let mut base: Vec<String> = ["--no-color", "--no-ext-diff", "--no-renames"]
            .map(String::from)
            .to_vec();
        base.push(format!("-U{}", opts.context.min(DiffOptions::MAX_CONTEXT)));
        if opts.ignore_whitespace {
            base.push("-w".into());
        }
        let (path, mut args): (&str, Vec<String>) = match spec {
            DiffSpec::Unstaged { path } => {
                check_arg("path", path)?;
                // Untracked files have no diff in git's eyes: show their content as additions.
                let tracked = self
                    .git
                    .read(&self.root, ["ls-files", "--error-unmatch", "--", path])
                    .is_ok();
                if !tracked {
                    let bytes = std::fs::read(self.root.join(path))
                        .map_err(|e| AppError::InvalidArgument(format!("cannot read {path}: {e}")))?;
                    return Ok(diff::untracked(path, &bytes));
                }
                let mut a = vec!["diff".to_string()];
                a.extend(base.iter().map(|s| s.to_string()));
                (path, a)
            }
            DiffSpec::Staged { path } => {
                check_arg("path", path)?;
                let mut a = vec!["diff".to_string(), "--cached".to_string()];
                a.extend(base.iter().map(|s| s.to_string()));
                (path, a)
            }
            DiffSpec::Commit { oid, path } => {
                check_arg("commit", oid)?;
                check_arg("path", path)?;
                let mut a = vec!["show".to_string(), "--format=".to_string()];
                a.extend(base.iter().map(|s| s.to_string()));
                a.push(oid.clone());
                (path, a)
            }
            DiffSpec::Compare { from, to, path } => {
                check_arg("ref", from)?;
                check_arg("ref", to)?;
                check_arg("path", path)?;
                let mut a = vec!["diff".to_string()];
                a.extend(base.iter().map(|s| s.to_string()));
                a.push(from.clone());
                a.push(to.clone());
                (path, a)
            }
        };
        args.push("--".into());
        args.push(path.to_string());
        let out = self.git.read(&self.root, args)?;
        Ok(diff::parse(path, &out.stdout_str()))
    }

    /// Discard working-tree changes. Tracked files are restored; untracked files are removed.
    pub fn discard(&self, paths: &[String]) -> AppResult<()> {
        let status = self.status()?;
        let (mut restore, mut clean): (Vec<String>, Vec<String>) = (vec![], vec![]);
        for p in paths {
            check_arg("path", p)?;
            match status.entries.iter().find(|e| &e.path == p) {
                Some(e) if e.unstaged == Some(ChangeKind::Untracked) => clean.push(p.clone()),
                Some(e) if e.unstaged.is_some() => restore.push(p.clone()),
                _ => {}
            }
        }
        if !restore.is_empty() {
            let mut a = vec!["restore".to_string(), "--".to_string()];
            a.extend(restore);
            self.git.write(&self.root, a)?;
        }
        if !clean.is_empty() {
            let mut a = vec!["clean".to_string(), "-f".to_string(), "--".to_string()];
            a.extend(clean);
            self.git.write(&self.root, a)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_log_records() {
        let raw = "abc\x1fp1 p2\x1fAnn\x1fa@x\x1f1700000000\x1fHEAD -> main, tag: v1\x1fhello\x1e\ndef\x1f\x1fBob\x1fb@x\x1f1\x1f\x1fsecond\x1e";
        let c = parse_log(raw);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].parents, vec!["p1", "p2"]);
        assert_eq!(c[0].refs, vec!["HEAD -> main", "tag: v1"]);
        assert!(c[1].parents.is_empty() && c[1].refs.is_empty());
        assert_eq!(c[1].subject, "second");
    }
}
