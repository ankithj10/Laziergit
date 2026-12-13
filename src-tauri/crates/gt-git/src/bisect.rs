//! `git bisect`: find the commit that introduced a bug by marking commits good or bad.

use crate::repo::{check_arg, Repo};
use gt_core::{AppError, AppResult, BisectMark, BisectState};

/// A line of `git bisect log` such as `# bad: [<oid>] <subject>`.
fn parse_mark(line: &str) -> Option<(&str, BisectMark)> {
    let rest = line.strip_prefix("# ")?;
    let (kind, rest) = rest.split_once(": [")?;
    let (oid, subject) = rest.split_once("] ")?;
    let verdict = match kind {
        "bad" | "good" | "skip" => kind,
        // git 2.55 started quoting the term.
        "first bad commit" | "first 'bad' commit" => "culprit",
        _ => return None,
    };
    Some((
        verdict,
        BisectMark {
            verdict: verdict.to_string(),
            oid: oid.to_string(),
            subject: subject.to_string(),
        },
    ))
}

/// Split the log into verdict marks and the culprit, when git found one.
pub fn parse_log(raw: &str) -> (Vec<BisectMark>, Option<BisectMark>) {
    let mut marks = Vec::new();
    let mut culprit = None;
    for line in raw.lines() {
        match parse_mark(line.trim_end()) {
            Some(("culprit", m)) => {
                culprit = Some(BisectMark {
                    verdict: "bad".into(),
                    ..m
                })
            }
            Some((_, m)) => marks.push(m),
            None => {}
        }
    }
    (marks, culprit)
}

impl Repo {
    /// Begin a session: `bad` is a commit known to have the bug, `good` one known not to.
    pub fn bisect_start(&self, bad: &str, good: &str) -> AppResult<()> {
        check_arg("commit", bad)?;
        check_arg("commit", good)?;
        if let Some(op) = self.operation() {
            return Err(AppError::InvalidArgument(format!(
                "finish or abort the {op} operation first"
            )));
        }
        self.git
            .write(&self.root, ["bisect", "start", bad, good, "--"])
            .map(|_| ())
    }

    /// `verdict`: `good`, `bad` or `skip`, applied to the checked-out commit unless `rev` is given.
    pub fn bisect_mark(&self, verdict: &str, rev: Option<&str>) -> AppResult<()> {
        if self.operation().as_deref() != Some("bisecting") {
            return Err(AppError::InvalidArgument("no bisect session is running".into()));
        }
        if !matches!(verdict, "good" | "bad" | "skip") {
            return Err(AppError::InvalidArgument(format!("unknown bisect verdict: {verdict}")));
        }
        let mut args = vec!["bisect".to_string(), verdict.to_string()];
        if let Some(r) = rev.filter(|r| !r.is_empty()) {
            check_arg("commit", r)?;
            args.push(r.to_string());
        }
        self.git.write(&self.root, args).map(|_| ())
    }

    /// End the session and return to the branch it started from.
    pub fn bisect_reset(&self) -> AppResult<()> {
        self.git.write(&self.root, ["bisect", "reset"]).map(|_| ())
    }

    pub fn bisect_state(&self) -> AppResult<BisectState> {
        if self.operation().as_deref() != Some("bisecting") {
            return Ok(BisectState::default());
        }
        let log = self
            .git
            .read(&self.root, ["bisect", "log"])
            .map(|o| o.stdout_str())
            .unwrap_or_default();
        let (marks, culprit) = parse_log(&log);
        let head = self
            .git
            .read(&self.root, ["log", "-1", "--format=%H%x1f%s", "HEAD"])
            .ok()
            .map(|o| o.stdout_str());
        let (current, current_subject) = match head.as_deref().and_then(|h| h.trim_end().split_once('\x1f')) {
            Some((o, s)) => (Some(o.to_string()), Some(s.to_string())),
            None => (None, None),
        };
        let remaining = self.bisect_remaining();
        let steps = remaining.map(|n| if n <= 1 { 0 } else { 32 - (n - 1).leading_zeros() });
        Ok(BisectState {
            active: true,
            current,
            current_subject,
            marks,
            remaining,
            steps,
            culprit,
        })
    }

    /// Commits still in play: reachable from the bad end, not from any good one.
    fn bisect_remaining(&self) -> Option<u32> {
        let refs = self
            .git
            .read(
                &self.root,
                ["for-each-ref", "--format=%(refname) %(objectname)", "refs/bisect/"],
            )
            .ok()?
            .stdout_str();
        let mut bad = None;
        let mut good = Vec::new();
        for l in refs.lines() {
            let (name, oid) = l.split_once(' ')?;
            if name == "refs/bisect/bad" {
                bad = Some(oid.to_string());
            } else if name.starts_with("refs/bisect/good-") {
                good.push(oid.to_string());
            }
        }
        let bad = bad?;
        if good.is_empty() {
            return None;
        }
        let mut args = vec!["rev-list".to_string(), "--count".into(), bad, "--not".into()];
        args.extend(good);
        self.git.read(&self.root, args).ok()?.stdout_str().trim().parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_bisect_log() {
        let raw = "git bisect start 'b' 'a'\n# status: waiting for both good and bad commits\n# bad: [bbb] broke it\ngit bisect bad bbb\n# good: [aaa] fine\ngit bisect good aaa\n# skip: [ccc] build error\n# first bad commit: [ddd] the culprit\n";
        let (marks, culprit) = parse_log(raw);
        assert_eq!(
            marks
                .iter()
                .map(|m| (m.verdict.as_str(), m.oid.as_str()))
                .collect::<Vec<_>>(),
            [("bad", "bbb"), ("good", "aaa"), ("skip", "ccc")]
        );
        assert_eq!(marks[0].subject, "broke it");
        assert_eq!(culprit.unwrap().oid, "ddd");
    }

    #[test]
    fn parses_the_quoted_culprit_line_of_newer_git() {
        let (_, culprit) = parse_log("# first 'bad' commit: [ddd] the culprit\n");
        assert_eq!(culprit.unwrap().oid, "ddd");
    }
}
