//! Smaller history helpers: find the commit a fixup belongs to, change a commit's author or add a
//! co-author, and cut selected hunks or lines out of an old commit.

use crate::patch::{build_patch, parse_raw};
use crate::repo::{check_arg, Repo};
use gt_core::{AppError, AppResult, DiffOptions, HunkSelection};
use std::collections::BTreeSet;

/// `(path, first old line, old line count)` for every hunk of a `-U0` diff.
fn zero_context_hunks(diff: &str) -> Vec<(String, u32, u32)> {
    let mut out = Vec::new();
    let mut path: Option<String> = None;
    for line in diff.lines() {
        if let Some(p) = line.strip_prefix("--- ") {
            // Git appends a tab after names that contain spaces; /dev/null means a new file.
            path = p
                .trim_end_matches('\t')
                .strip_prefix("a/")
                .filter(|p| !p.starts_with('"'))
                .map(String::from);
        } else if let Some(rest) = line.strip_prefix("@@ -") {
            let old = rest.split(' ').next().unwrap_or("");
            let mut it = old.split(',');
            let start = it.next().and_then(|s| s.parse::<u32>().ok());
            let len = it.next().map_or(Some(1), |s| s.parse::<u32>().ok());
            if let (Some(p), Some(start), Some(len)) = (&path, start, len) {
                out.push((p.clone(), start, len));
            }
        }
    }
    out
}

/// `Name <email>`, as git's `--author` wants it.
fn check_identity(who: &str) -> AppResult<()> {
    let ok = who
        .strip_suffix('>')
        .and_then(|s| s.split_once(" <"))
        .is_some_and(|(name, mail)| {
            !name.trim().is_empty()
                && mail.contains('@')
                && ![name, mail].iter().any(|p| p.contains(['<', '>', '\n', '\0']))
        });
    if ok && !who.starts_with('-') {
        Ok(())
    } else {
        Err(AppError::InvalidArgument(format!(
            "expected \"Name <email>\", got {who:?}"
        )))
    }
}

/// Append a trailer to a commit message, joining an existing trailer block when there is one.
fn with_trailer(msg: &str, trailer: &str) -> String {
    let msg = msg.trim_end();
    if msg.lines().any(|l| l == trailer) {
        return msg.to_string();
    }
    let is_trailer = |l: &str| {
        l.split_once(": ")
            .is_some_and(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
    };
    let paragraphs = msg.split("\n\n").count();
    let joins = paragraphs > 1 && msg.rsplit("\n\n").next().is_some_and(|p| p.lines().all(is_trailer));
    format!("{msg}{}{trailer}\n", if joins { "\n" } else { "\n\n" })
}

impl Repo {
    /// The commit that the current changes (staged ones if any, else unstaged) belong in, found by
    /// blaming the lines they touch. Only unpushed commits qualify; changes that spread over several
    /// commits, or touch none of them, are an error that says why.
    pub fn find_fixup_base(&self) -> AppResult<String> {
        let staged = self.git.read(&self.root, ["diff", "--cached", "--quiet"]).is_err();
        let mut args = vec!["diff".to_string()];
        if staged {
            args.push("--cached".into());
        }
        args.extend(["-U0", "--no-color", "--no-ext-diff", "--no-renames"].map(String::from));
        let diff = self.git.read(&self.root, args)?.stdout_str();
        let hunks = zero_context_hunks(&diff);
        if hunks.is_empty() {
            return Err(AppError::InvalidArgument(
                "there are no changes to find a base commit for".into(),
            ));
        }
        let candidates: BTreeSet<String> = self
            .git
            .read(&self.root, ["rev-list", "HEAD", "--not", "--remotes"])?
            .stdout_str()
            .split_whitespace()
            .map(String::from)
            .collect();
        if candidates.is_empty() {
            return Err(AppError::InvalidArgument(
                "every commit is already on a remote; nothing to fix up".into(),
            ));
        }
        let mut found = BTreeSet::new();
        let mut outside = false;
        for (path, start, len) in hunks {
            // A pure addition has no old lines: look at the lines on either side of the insertion.
            let lines: Vec<u32> = if len == 0 {
                vec![start, start + 1]
            } else {
                (start..start + len).collect()
            };
            for n in lines.into_iter().filter(|n| *n >= 1) {
                let range = format!("{n},{n}");
                let Ok(out) = self.git.read(
                    &self.root,
                    [
                        "blame",
                        "--porcelain",
                        "-L",
                        range.as_str(),
                        "HEAD",
                        "--",
                        path.as_str(),
                    ],
                ) else {
                    continue;
                };
                for b in crate::inspect::parse_blame(&out.stdout_str()) {
                    if candidates.contains(&b.oid) {
                        found.insert(b.oid);
                    } else {
                        outside = true;
                    }
                }
            }
        }
        match found.len() {
            1 => Ok(found.into_iter().next().unwrap()),
            0 if outside => Err(AppError::InvalidArgument(
                "the changed lines come from commits that are already on a remote".into(),
            )),
            0 => Err(AppError::InvalidArgument(
                "could not tell which commit these changes belong to".into(),
            )),
            _ => {
                let subjects: Vec<String> = found
                    .iter()
                    .filter_map(|o| {
                        self.git
                            .read(&self.root, ["log", "-1", "--format=%h %s", o.as_str()])
                            .ok()
                    })
                    .map(|o| o.stdout_str().trim().to_string())
                    .collect();
                Err(AppError::InvalidArgument(format!(
                    "the changes touch lines from several commits: {}",
                    subjects.join("; ")
                )))
            }
        }
    }

    /// Run `commit --amend` on `oid`. HEAD is amended in place (`--only` keeps the index out of it);
    /// an older commit is reached by pausing a rebase on it, amending, and continuing.
    fn amend_at(&self, oid: &str, extra: &[String]) -> AppResult<()> {
        self.ensure_idle()?;
        let oid = self.resolve_commit(oid)?;
        let mut args: Vec<String> = ["commit", "--amend", "--only", "--allow-empty", "--no-verify", "-q"]
            .map(String::from)
            .to_vec();
        args.extend(extra.iter().cloned());
        if self.resolve_commit("HEAD")? == oid {
            self.backup_head();
            return self.git.write(&self.root, args).map(|_| ());
        }
        self.edit_commit(&oid, "edit", None)?;
        if let Err(e) = self.git.write(&self.root, args) {
            let _ = self.operation_action("abort");
            return Err(e);
        }
        self.operation_action("continue")
    }

    /// Set a commit's author to `Name <email>`, or to the configured identity when `author` is `None`.
    pub fn set_commit_author(&self, oid: &str, author: Option<&str>) -> AppResult<()> {
        let extra = match author {
            Some(a) => {
                check_identity(a)?;
                vec!["--no-edit".to_string(), format!("--author={a}")]
            }
            None => vec!["--no-edit".to_string(), "--reset-author".to_string()],
        };
        self.amend_at(oid, &extra)
    }

    /// Add a `Co-authored-by` trailer (`Name <email>`) to a commit's message.
    pub fn add_co_author(&self, oid: &str, who: &str) -> AppResult<()> {
        check_identity(who)?;
        let message = with_trailer(&self.commit_message(oid)?, &format!("Co-authored-by: {who}"));
        self.amend_at(oid, &["-m".to_string(), message])
    }

    /// Cut the selected hunks/lines of one file out of an old commit. Later commits that built on them
    /// may conflict, which pauses the rebase for the resolver as usual.
    pub fn remove_from_commit(&self, oid: &str, path: &str, picks: &[HunkSelection], context: u32) -> AppResult<()> {
        self.move_patch(oid, path, picks, context, PatchDest::Discard)
    }

    /// Cut the selected hunks/lines out of an old commit and put them somewhere else: back into the
    /// index and working tree, or into a new commit that directly follows the original.
    pub fn move_patch(
        &self,
        oid: &str,
        path: &str,
        picks: &[HunkSelection],
        context: u32,
        dest: PatchDest,
    ) -> AppResult<()> {
        check_arg("path", path)?;
        if let PatchDest::NewCommit(msg) = &dest {
            if msg.trim().is_empty() {
                return Err(AppError::InvalidArgument("the new commit needs a message".into()));
            }
        }
        self.ensure_idle()?;
        let oid = self.resolve_commit(oid)?;
        let before = match self.first_parent(&oid) {
            Some(p) => p,
            None => self
                .git
                .write_stdin(&self.root, ["hash-object", "-t", "tree", "--stdin"], b"")?
                .stdout_str()
                .trim()
                .to_string(),
        };
        let raw = self.git.read(
            &self.root,
            [
                "diff".to_string(),
                "--no-color".into(),
                "--no-ext-diff".into(),
                "--no-renames".into(),
                format!("-U{}", context.min(DiffOptions::MAX_CONTEXT)),
                before,
                oid.clone(),
                "--".into(),
                path.to_string(),
            ],
        )?;
        let text =
            String::from_utf8(raw.stdout).map_err(|_| AppError::InvalidArgument("file is not valid UTF-8".into()))?;
        // Reverse patches keep unselected additions as context, so they match the commit's own tree.
        let Some(patch) = build_patch(path, &parse_raw(&text), picks, true)? else {
            return Ok(());
        };
        let apply = |reverse: bool| {
            let mut args = vec!["apply", "--index", "--recount", "--whitespace=nowarn"];
            if reverse {
                args.push("--reverse");
            }
            args.push("-");
            self.git.write_stdin(&self.root, args, patch.as_bytes()).map(|_| ())
        };
        self.edit_commit(&oid, "edit", None)?;
        let paused = apply(true)
            .and_then(|_| {
                self.git.write(
                    &self.root,
                    ["commit", "--amend", "--allow-empty", "--no-verify", "--no-edit", "-q"],
                )
            })
            .and_then(|_| match &dest {
                // Re-applying on the commit's own tree cannot conflict.
                PatchDest::NewCommit(msg) => apply(false).and_then(|_| {
                    self.git
                        .write(&self.root, ["commit", "--no-verify", "-q", "-m", msg.as_str()])
                        .map(|_| ())
                }),
                _ => Ok(()),
            });
        if let Err(e) = paused {
            let _ = self.operation_action("abort");
            return Err(e);
        }
        self.operation_action("continue")?;
        if matches!(dest, PatchDest::Index) {
            apply(false).map_err(|e| {
                AppError::InvalidArgument(format!(
                    "the patch was cut out of the commit but later commits changed the same lines, so it could                      not be applied to your working tree ({e}). The previous tip is under refs/lazier-git/backup/."
                ))
            })?;
        }
        Ok(())
    }
}

/// Where the lines cut out of a commit go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchDest {
    /// Nowhere: they are simply dropped (the previous tip stays in a backup ref).
    Discard,
    /// Into the index and working tree on top of the rewritten branch.
    Index,
    /// Into a new commit with this message, placed right after the original.
    NewCommit(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_zero_context_hunks() {
        let d = "diff --git a/a.txt b/a.txt\n--- a/a.txt\n+++ b/a.txt\n@@ -2 +2 @@\n-x\n+y\n@@ -5,0 +6,2 @@\n+p\n+q\ndiff --git a/n b/n\nnew file mode 100644\n--- /dev/null\n+++ b/n\n@@ -0,0 +1 @@\n+z\n";
        assert_eq!(
            zero_context_hunks(d),
            vec![("a.txt".into(), 2, 1), ("a.txt".into(), 5, 0)]
        );
    }

    #[test]
    fn identity_must_be_name_and_email() {
        assert!(check_identity("Ann Lee <ann@x.org>").is_ok());
        for bad in ["Ann", "<a@x>", "Ann <nope>", "--x <a@b>", "A <a@b> <c@d>"] {
            assert!(check_identity(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn trailer_joins_or_starts_a_block() {
        let t = "Co-authored-by: A <a@b>";
        assert_eq!(with_trailer("subject", t), format!("subject\n\n{t}\n"));
        assert_eq!(
            with_trailer("subject\n\nbody text", t),
            format!("subject\n\nbody text\n\n{t}\n")
        );
        assert_eq!(
            with_trailer("subject\n\nSigned-off-by: S <s@b>", t),
            format!("subject\n\nSigned-off-by: S <s@b>\n{t}\n")
        );
        assert_eq!(with_trailer(&format!("s\n\n{t}"), t), format!("s\n\n{t}"));
    }
}
