//! Rewriting history: scripted interactive rebase (ADR 7), one-off commit actions built on it,
//! fixup/amend commits with autosquash, cherry-pick and revert.
//!
//! The todo is written by us and handed to git through `GIT_SEQUENCE_EDITOR`, so no editor ever opens.
//! Every rewrite saves the old tip under `refs/lazier-git/backup/` first.

use crate::repo::{check_arg, Repo};
use gt_core::{brand, AppError, AppResult, TodoAction, TodoItem};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Quote for the POSIX shell git runs editors through (Git for Windows ships one).
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn sh_path(p: &Path) -> String {
    sh_quote(&p.display().to_string().replace('\\', "/"))
}

/// Render a todo file. A reword becomes a pick followed by an `exec` that replaces the message, because
/// the todo format cannot carry a message; `$LAZIER_GIT_GIT` is the exact git binary we are driving.
fn render_todo(items: &[TodoItem], messages: &[Option<PathBuf>], refs: &HashMap<String, Vec<String>>) -> String {
    let mut out = String::new();
    // Branches pointing at commits of the range follow them (`update-ref`), after the whole squash run.
    let mut pending: Vec<&str> = Vec::new();
    for (i, (it, msg)) in items.iter().zip(messages).enumerate() {
        let verb = match it.action {
            TodoAction::Pick | TodoAction::Reword => "pick",
            TodoAction::Edit => "edit",
            TodoAction::Squash => "squash",
            TodoAction::Fixup => "fixup",
            TodoAction::Drop => "drop",
        };
        out.push_str(&format!("{verb} {}\n", it.oid));
        if let (TodoAction::Reword, Some(path)) = (it.action, msg) {
            out.push_str(&format!(
                "exec \"$LAZIER_GIT_GIT\" commit --amend --allow-empty -q -F {}\n",
                sh_path(path)
            ));
        }
        if it.action != TodoAction::Drop {
            pending.extend(refs.get(&it.oid).into_iter().flatten().map(String::as_str));
        }
        // A squash melds into the last kept commit even across dropped ones, so look past drops.
        let melds_next = matches!(
            items[i + 1..].iter().map(|n| n.action).find(|a| *a != TodoAction::Drop),
            Some(TodoAction::Squash | TodoAction::Fixup)
        );
        if !melds_next {
            for name in pending.drain(..) {
                out.push_str(&format!("update-ref refs/heads/{name}\n"));
            }
        }
    }
    out
}

/// Temp directory removed on drop, holding the todo and message files for one rebase.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> AppResult<Self> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("{}rebase-{}-{nanos}", brand::TEMP_PREFIX, std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| AppError::Unknown(format!("cannot create temp dir: {e}")))?;
        Ok(Scratch(dir))
    }

    fn write(&self, name: &str, text: &str) -> AppResult<PathBuf> {
        let p = self.0.join(name);
        std::fs::write(&p, text).map_err(|e| AppError::Unknown(format!("cannot write {name}: {e}")))?;
        Ok(p)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Repo {
    pub(crate) fn ensure_idle(&self) -> AppResult<()> {
        match self.operation() {
            Some(op) => Err(AppError::InvalidArgument(format!(
                "finish or abort the {op} operation first"
            ))),
            None => Ok(()),
        }
    }

    /// Full oid of a commit-ish.
    pub(crate) fn resolve_commit(&self, rev: &str) -> AppResult<String> {
        check_arg("commit", rev)?;
        let out = self
            .git
            .read(
                &self.root,
                ["rev-parse", "--verify", "-q", &format!("{rev}^{{commit}}")],
            )
            .map_err(|_| AppError::InvalidArgument(format!("unknown commit: {rev}")))?;
        Ok(out.stdout_str().trim().to_string())
    }

    pub(crate) fn first_parent(&self, oid: &str) -> Option<String> {
        self.git
            .read(&self.root, ["rev-parse", "--verify", "-q", &format!("{oid}^")])
            .ok()
            .map(|o| o.stdout_str().trim().to_string())
            .filter(|s| !s.is_empty())
    }

    /// Full message of a commit (subject and body), without trailing whitespace.
    pub fn commit_message(&self, oid: &str) -> AppResult<String> {
        let oid = self.resolve_commit(oid)?;
        let out = self.git.read(&self.root, ["log", "-1", "--format=%B", oid.as_str()])?;
        Ok(out.stdout_str().trim_end().to_string())
    }

    /// The commits from `oid` (inclusive) up to HEAD, oldest first, all picks. Merge commits in that
    /// range are refused: a plain rebase would flatten them.
    pub fn rebase_plan(&self, oid: &str) -> AppResult<Vec<TodoItem>> {
        let oid = self.resolve_commit(oid)?;
        let is_ancestor = self
            .git
            .read(&self.root, ["merge-base", "--is-ancestor", oid.as_str(), "HEAD"])
            .is_ok();
        if !is_ancestor {
            return Err(AppError::InvalidArgument(
                "that commit is not part of the current branch".into(),
            ));
        }
        // `oid^@` is every parent of oid, so the root commit simply excludes nothing.
        self.plan_range(&format!("{oid}^@"))
    }

    /// The commits of the current branch that are not on `onto`, oldest first, all picks: what
    /// `git rebase -i <onto>` would replay.
    pub fn rebase_plan_onto(&self, onto: &str) -> AppResult<Vec<TodoItem>> {
        check_arg("branch", onto)?;
        let onto = self.resolve_commit(onto)?;
        let items = self.plan_range(&onto)?;
        if items.is_empty() {
            return Err(AppError::InvalidArgument(
                "the current branch has no commits that are not already on that branch".into(),
            ));
        }
        Ok(items)
    }

    fn plan_range(&self, exclude: &str) -> AppResult<Vec<TodoItem>> {
        let mut args: Vec<String> = [
            "log",
            "--reverse",
            "--topo-order",
            "--format=%H%x1f%P%x1f%s%x1e",
            "HEAD",
            "--not",
        ]
        .map(String::from)
        .to_vec();
        args.push(exclude.to_string());
        let out = self.git.read(&self.root, args)?;
        let mut items = Vec::new();
        for rec in out.stdout_str().split('\x1e') {
            let f: Vec<&str> = rec.trim_start_matches('\n').split('\x1f').collect();
            if f.len() < 3 || f[0].is_empty() {
                continue;
            }
            if f[1].split_whitespace().count() > 1 {
                return Err(AppError::InvalidArgument(
                    "the range contains a merge commit; interactive rebase would flatten it".into(),
                ));
            }
            items.push(TodoItem {
                action: TodoAction::Pick,
                oid: f[0].to_string(),
                subject: f[2].to_string(),
                message: None,
            });
        }
        Ok(items)
    }

    /// Apply an edited plan. `items` is the whole range from [`Repo::rebase_plan`] (same commits, any
    /// order and actions): leaving one out is refused, dropping must be explicit.
    pub fn rebase_interactive(&self, start: &str, items: &[TodoItem]) -> AppResult<()> {
        self.ensure_idle()?;
        let plan = self.rebase_plan(start)?;
        Self::check_todo(&plan, items)?;
        let start = self.resolve_commit(start)?;
        self.backup_head();
        let base = self.first_parent(&start);
        self.run_todo(base, items)
    }

    /// Like [`Repo::rebase_interactive`], but replays the branch's own commits onto `onto`
    /// (`git rebase -i <onto>`), so the plan can be reordered while the branch moves.
    pub fn rebase_interactive_onto(&self, onto: &str, items: &[TodoItem]) -> AppResult<()> {
        self.ensure_idle()?;
        let plan = self.rebase_plan_onto(onto)?;
        Self::check_todo(&plan, items)?;
        let onto = self.resolve_commit(onto)?;
        self.backup_head();
        self.run_todo(Some(onto), items)
    }

    fn check_todo(plan: &[TodoItem], items: &[TodoItem]) -> AppResult<()> {
        let mut want: Vec<&str> = plan.iter().map(|i| i.oid.as_str()).collect();
        let mut got: Vec<&str> = items.iter().map(|i| i.oid.as_str()).collect();
        want.sort_unstable();
        got.sort_unstable();
        if want != got {
            return Err(AppError::InvalidArgument(
                "the todo must list every commit of the range exactly once (use drop to remove one)".into(),
            ));
        }
        if let Some(first) = items.iter().find(|i| i.action != TodoAction::Drop) {
            if matches!(first.action, TodoAction::Squash | TodoAction::Fixup) {
                return Err(AppError::InvalidArgument(
                    "the first commit has nothing to squash into".into(),
                ));
            }
        }
        for it in items {
            if it.action == TodoAction::Reword && it.message.as_deref().unwrap_or("").trim().is_empty() {
                return Err(AppError::InvalidArgument("a reworded commit needs a message".into()));
            }
        }
        Ok(())
    }

    /// Run `git rebase -i` with a generated todo. `base` is what to rebase onto; `None` means `--root`.
    fn run_todo(&self, base: Option<String>, items: &[TodoItem]) -> AppResult<()> {
        let scratch = Scratch::new()?;
        let mut messages = Vec::with_capacity(items.len());
        for (i, it) in items.iter().enumerate() {
            messages.push(match (it.action, &it.message) {
                (TodoAction::Reword, Some(m)) => Some(scratch.write(&format!("msg{i}.txt"), m.trim_end())?),
                _ => None,
            });
        }
        let mut refs: HashMap<String, Vec<String>> = HashMap::new();
        if self.supports_update_refs() {
            for (name, oid) in self.movable_branches()? {
                if items.iter().any(|i| i.oid == oid) {
                    refs.entry(oid).or_default().push(name);
                }
            }
        }
        let todo = scratch.write("todo.txt", &render_todo(items, &messages, &refs))?;
        let editor = format!("cp {}", sh_path(&todo));
        let exe = self.git.exe().display().to_string();
        let mut args = vec!["rebase".to_string(), "-i".into(), "--autostash".into()];
        match base {
            Some(base) => args.push(base),
            None => args.push("--root".into()),
        }
        self.drive_rebase(
            args,
            &[
                ("GIT_SEQUENCE_EDITOR", editor.as_str()),
                ("GIT_EDITOR", "true"),
                ("LAZIER_GIT_GIT", exe.as_str()),
            ],
        )
    }

    /// A rebase that stops (conflict) exits non-zero but is not a failure: report `Conflict` so the UI
    /// switches to the resolver. An `edit` stop exits zero and just leaves the banner up.
    fn drive_rebase(&self, args: Vec<String>, env: &[(&str, &str)]) -> AppResult<()> {
        match self.git.write_env(&self.root, args, env) {
            Err(e) if self.operation().as_deref() == Some("rebasing") => Err(AppError::Conflict(format!(
                "rebase stopped; resolve the conflicts, stage the files, then continue (or skip/abort). {e}"
            ))),
            other => other.map(|_| ()),
        }
    }

    /// One-off history edits on a single commit, by generating the todo. `action` is one of
    /// `drop`, `squash` (into the older neighbour), `fixup` (same, discarding this message),
    /// `reword` (needs `message`), `edit`, `move_up` (towards HEAD) or `move_down`.
    pub fn edit_commit(&self, oid: &str, action: &str, message: Option<&str>) -> AppResult<()> {
        self.ensure_idle()?;
        let oid = self.resolve_commit(oid)?;
        // squash, fixup and move_down touch the commit below, so the range starts one earlier.
        let start = match action {
            "squash" | "fixup" | "move_down" => self
                .first_parent(&oid)
                .ok_or_else(|| AppError::InvalidArgument("the root commit has nothing below it".into()))?,
            "drop" | "reword" | "edit" | "move_up" => oid.clone(),
            other => return Err(AppError::InvalidArgument(format!("unknown history action: {other}"))),
        };
        let mut items = self.rebase_plan(&start)?;
        let idx = items
            .iter()
            .position(|i| i.oid == oid)
            .ok_or_else(|| AppError::Unknown("commit missing from its own range".into()))?;
        match action {
            "drop" => items[idx].action = TodoAction::Drop,
            "squash" => items[idx].action = TodoAction::Squash,
            "fixup" => items[idx].action = TodoAction::Fixup,
            "edit" => items[idx].action = TodoAction::Edit,
            "reword" => {
                let m = message.map(str::trim).filter(|m| !m.is_empty());
                items[idx].action = TodoAction::Reword;
                items[idx].message = Some(
                    m.ok_or_else(|| AppError::InvalidArgument("commit message is empty".into()))?
                        .to_string(),
                );
            }
            "move_up" => {
                if idx + 1 >= items.len() {
                    return Err(AppError::InvalidArgument("already the newest commit".into()));
                }
                items.swap(idx, idx + 1);
            }
            "move_down" => items.swap(idx - 1, idx),
            _ => unreachable!(),
        }
        self.backup_head();
        let base = self.first_parent(&start);
        self.run_todo(base, &items)
    }

    /// `git rebase --onto <onto> <base>`: replay the commits after `base` (exclusive, the marked base
    /// commit) onto `onto`. Lets a stack of commits be lifted off the branch it grew on.
    pub fn rebase_onto_base(&self, onto: &str, base: &str) -> AppResult<()> {
        check_arg("branch", onto)?;
        self.ensure_idle()?;
        let base = self.resolve_commit(base)?;
        let is_ancestor = self
            .git
            .read(&self.root, ["merge-base", "--is-ancestor", base.as_str(), "HEAD"])
            .is_ok();
        if !is_ancestor {
            return Err(AppError::InvalidArgument(
                "the marked base commit is not part of the current branch".into(),
            ));
        }
        self.backup_head();
        self.drive_rebase(
            {
                let mut a = vec!["rebase".to_string(), "--autostash".into()];
                if self.supports_update_refs() {
                    a.push("--update-refs".into());
                }
                a.extend(["--onto".to_string(), onto.into(), base]);
                a
            },
            &[("GIT_EDITOR", "true")],
        )
    }

    /// Move `oid` and every commit after it (up to HEAD) onto a new branch, check that branch out and
    /// rewind the old one to just before `oid`. Nothing is rewritten: the commits keep their ids.
    pub fn move_commits_to_branch(&self, oid: &str, name: &str) -> AppResult<()> {
        check_arg("branch name", name)?;
        self.ensure_idle()?;
        self.git
            .read(&self.root, ["check-ref-format", "--branch", name])
            .map_err(|_| AppError::InvalidArgument(format!("invalid branch name: {name}")))?;
        let oid = self.resolve_commit(oid)?;
        let old = self
            .git
            .read(&self.root, ["symbolic-ref", "--short", "-q", "HEAD"])
            .map(|o| o.stdout_str().trim().to_string())
            .map_err(|_| {
                AppError::InvalidArgument("HEAD is detached; there is no branch to move commits off".into())
            })?;
        let parent = self
            .first_parent(&oid)
            .ok_or_else(|| AppError::InvalidArgument("the root commit cannot be moved off its branch".into()))?;
        let reachable = self
            .git
            .read(&self.root, ["merge-base", "--is-ancestor", oid.as_str(), "HEAD"])
            .is_ok();
        if !reachable {
            return Err(AppError::InvalidArgument(
                "that commit is not part of the current branch".into(),
            ));
        }
        self.backup_head();
        self.git.write(&self.root, ["switch", "-c", name])?;
        self.git
            .write(&self.root, ["branch", "-f", old.as_str(), parent.as_str()])
            .map(|_| ())
    }

    /// `kind`: `fixup` (a `fixup!` commit from the staged changes) or `amend` (an `amend!` commit, which
    /// also rewords on autosquash; needs git 2.32).
    pub fn create_fixup(&self, oid: &str, kind: &str) -> AppResult<()> {
        let oid = self.resolve_commit(oid)?;
        let flag = match kind {
            "fixup" => format!("--fixup={oid}"),
            "amend" => {
                if self.git.version < (2, 32, 0) {
                    return Err(AppError::InvalidArgument(
                        "amend! commits need git 2.32 or newer".into(),
                    ));
                }
                format!("--fixup=amend:{oid}")
            }
            other => return Err(AppError::InvalidArgument(format!("unknown fixup kind: {other}"))),
        };
        self.git.write(&self.root, ["commit", flag.as_str()]).map(|_| ())
    }

    /// Fold every `fixup!`/`squash!`/`amend!` commit above `oid` into its target.
    pub fn autosquash(&self, oid: &str) -> AppResult<()> {
        self.ensure_idle()?;
        let oid = self.resolve_commit(oid)?;
        self.backup_head();
        self.autosquash_from(&oid)
    }

    fn autosquash_from(&self, oid: &str) -> AppResult<()> {
        let mut args = vec![
            "rebase".to_string(),
            "-i".into(),
            "--autosquash".into(),
            "--autostash".into(),
        ];
        if self.supports_update_refs() {
            args.push("--update-refs".into());
        }
        match self.first_parent(oid) {
            Some(base) => args.push(base),
            None => args.push("--root".into()),
        }
        // `true` as the sequence editor accepts the autosquashed todo as it is.
        self.drive_rebase(args, &[("GIT_SEQUENCE_EDITOR", "true"), ("GIT_EDITOR", "true")])
    }

    /// Amend an older commit with the staged changes: a fixup commit, then autosquash it in.
    pub fn amend_old_commit(&self, oid: &str) -> AppResult<()> {
        self.ensure_idle()?;
        let oid = self.resolve_commit(oid)?;
        let staged = self.git.read(&self.root, ["diff", "--cached", "--quiet"]);
        if staged.is_ok() {
            return Err(AppError::InvalidArgument(
                "nothing is staged to amend into that commit".into(),
            ));
        }
        self.backup_head();
        self.create_fixup(&oid, "fixup")?;
        self.autosquash_from(&oid)
    }

    /// Cherry-pick commits in the order given (oldest first). A conflict leaves the pick paused.
    pub fn cherry_pick(&self, oids: &[String]) -> AppResult<()> {
        self.ensure_idle()?;
        if oids.is_empty() {
            return Ok(());
        }
        let mut args = vec!["cherry-pick".to_string()];
        for o in oids {
            args.push(self.resolve_commit(o)?);
        }
        self.backup_head();
        self.drive_sequencer(args, "cherry-picking")
    }

    /// Revert one or more commits (newest first is the safe order). A merge commit is reverted
    /// against its first parent.
    pub fn revert(&self, oids: &[String]) -> AppResult<()> {
        self.ensure_idle()?;
        if oids.is_empty() {
            return Ok(());
        }
        let mut args = vec!["revert".to_string(), "--no-edit".to_string()];
        let mut resolved = Vec::new();
        for o in oids {
            resolved.push(self.resolve_commit(o)?);
        }
        if resolved.len() == 1 {
            let parents = self
                .git
                .read(&self.root, ["rev-list", "--parents", "-n1", resolved[0].as_str()])?
                .stdout_str()
                .split_whitespace()
                .count()
                - 1;
            if parents > 1 {
                args.extend(["-m".into(), "1".into()]);
            }
        }
        args.extend(resolved);
        self.drive_sequencer(args, "reverting")
    }

    fn drive_sequencer(&self, args: Vec<String>, op: &str) -> AppResult<()> {
        match self.git.write_env(&self.root, args, &[("GIT_EDITOR", "true")]) {
            Err(e) if self.operation().as_deref() == Some(op) => Err(AppError::Conflict(format!(
                "{op} stopped with conflicts; resolve them, stage the files, then continue (or skip/abort). {e}"
            ))),
            other => other.map(|_| ()),
        }
    }

    /// `continue`, `skip` or `abort` for whichever of rebase, cherry-pick or revert is paused.
    pub fn operation_action(&self, action: &str) -> AppResult<()> {
        let cmd = match self.operation().as_deref() {
            Some("cherry-picking") => "cherry-pick",
            Some("reverting") => "revert",
            _ => "rebase",
        };
        let flag = match action {
            "continue" => "--continue",
            "skip" => "--skip",
            "abort" => "--abort",
            other => return Err(AppError::InvalidArgument(format!("unknown action: {other}"))),
        };
        if cmd == "rebase" {
            return match action {
                "continue" => self.rebase_continue(),
                "skip" => self.rebase_skip(),
                _ => self.rebase_abort(),
            };
        }
        self.git
            .write_env(&self.root, [cmd, flag], &[("GIT_EDITOR", "true")])
            .map(|_| ())
            .map_err(|e| {
                if self.operation().is_some() && action != "abort" {
                    AppError::Conflict(format!("{cmd} stopped with conflicts. {e}"))
                } else {
                    e
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(action: TodoAction, oid: &str, message: Option<&str>) -> TodoItem {
        TodoItem {
            action,
            oid: oid.into(),
            subject: String::new(),
            message: message.map(String::from),
        }
    }

    #[test]
    fn renders_todo_with_reword_exec() {
        let items = [
            item(TodoAction::Pick, "aaaaaaa", None),
            item(TodoAction::Reword, "bbbbbbb", Some("x")),
            item(TodoAction::Squash, "ccccccc", None),
            item(TodoAction::Drop, "ddddddd", None),
        ];
        let msgs = [None, Some(PathBuf::from("C:\\tmp\\m 1.txt")), None, None];
        let mut refs = HashMap::new();
        refs.insert("ccccccc".to_string(), vec!["stack-b".to_string()]);
        refs.insert("ddddddd".to_string(), vec!["gone".to_string()]);
        let t = render_todo(&items, &msgs, &refs);
        assert_eq!(
            t,
            "pick aaaaaaa\npick bbbbbbb\nexec \"$LAZIER_GIT_GIT\" commit --amend --allow-empty -q -F 'C:/tmp/m 1.txt'\nsquash ccccccc\nupdate-ref refs/heads/stack-b\ndrop ddddddd\n"
        );
    }

    #[test]
    fn quotes_single_quotes() {
        assert_eq!(sh_quote("a'b"), r"'a'\''b'");
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        fn action() -> impl Strategy<Value = TodoAction> {
            prop_oneof![
                Just(TodoAction::Pick),
                Just(TodoAction::Reword),
                Just(TodoAction::Edit),
                Just(TodoAction::Squash),
                Just(TodoAction::Fixup),
                Just(TodoAction::Drop),
            ]
        }

        proptest! {
            /// For any todo: every commit is written exactly once in order, a reword is followed at once by
            /// its message exec, and `update-ref` lines name only kept commits' branches, once each, and
            /// never split a commit from the squash/fixup lines that meld into it.
            #[test]
            fn todo_is_faithful(
                actions in proptest::collection::vec(action(), 1..12),
                ref_on in proptest::collection::vec(proptest::option::of(0u8..3), 12),
            ) {
                let items: Vec<TodoItem> = actions
                    .iter()
                    .enumerate()
                    .map(|(i, a)| item(*a, &format!("{i:07x}"), Some("msg")))
                    .collect();
                let msgs: Vec<Option<PathBuf>> = items
                    .iter()
                    .map(|i| (i.action == TodoAction::Reword).then(|| PathBuf::from("m.txt")))
                    .collect();
                let mut refs: HashMap<String, Vec<String>> = HashMap::new();
                let mut next_branch = 0;
                for (i, n) in ref_on.iter().take(items.len()).enumerate() {
                    for _ in 0..n.unwrap_or(0) {
                        refs.entry(format!("{i:07x}")).or_default().push(format!("b{next_branch}"));
                        next_branch += 1;
                    }
                }
                let todo = render_todo(&items, &msgs, &refs);
                let lines: Vec<&str> = todo.lines().collect();

                let commit_lines: Vec<&str> = lines.iter().copied().filter(|l| !l.starts_with("exec ") && !l.starts_with("update-ref ")).collect();
                prop_assert_eq!(commit_lines.len(), items.len());
                for (l, it) in commit_lines.iter().zip(&items) {
                    prop_assert!(l.ends_with(&it.oid), "{} vs {}", l, it.oid);
                }
                for (i, l) in lines.iter().enumerate() {
                    if l.starts_with("exec ") {
                        prop_assert!(lines[i - 1].starts_with("pick "));
                    }
                    if l.starts_with("update-ref ") {
                        // The next kept commit, if any, must not meld into the one just written.
                        if let Some(n) = lines[i + 1..].iter().find(|l| !l.starts_with("drop ")) {
                            prop_assert!(!n.starts_with("squash ") && !n.starts_with("fixup "), "{}", todo);
                        }
                    }
                }
                let moved: Vec<&str> = lines.iter().filter_map(|l| l.strip_prefix("update-ref refs/heads/")).collect();
                let mut uniq = moved.clone();
                uniq.sort_unstable();
                uniq.dedup();
                prop_assert_eq!(uniq.len(), moved.len(), "a branch moved twice");
                let expected: usize = items
                    .iter()
                    .filter(|i| i.action != TodoAction::Drop)
                    .map(|i| refs.get(&i.oid).map_or(0, Vec::len))
                    .sum();
                prop_assert_eq!(moved.len(), expected);
            }
        }
    }
}
