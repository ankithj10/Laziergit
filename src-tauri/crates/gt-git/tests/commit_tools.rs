//! Fixup-base search, author edits, removing hunks from old commits, worktrees.

use gt_core::HunkSelection;
use gt_git::commit_tools::PatchDest;
use gt_git::runner::CommandLog;
use gt_git::{Git, Repo};
use gt_testkit::Fixture;

fn open(f: &Fixture) -> Repo {
    let git = Git::new(None, CommandLog::default()).expect("git available");
    Repo::open(git, f.path()).expect("open repo")
}

fn oid(f: &Fixture, rev: &str) -> String {
    f.git(&["rev-parse", rev]).trim().to_string()
}

fn linear() -> (Fixture, Repo) {
    let f = Fixture::new();
    f.commit_file("base.txt", "base\n", "base");
    f.commit_file("a.txt", "a1\na2\na3\n", "add a");
    f.commit_file("b.txt", "b1\nb2\nb3\n", "add b");
    f.commit_file("c.txt", "c\n", "add c");
    let repo = open(&f);
    (f, repo)
}

#[test]
fn fixup_base_follows_the_blamed_commit() {
    let (f, repo) = linear();
    f.write("a.txt", "a1\nA2\na3\n");
    assert_eq!(repo.find_fixup_base().unwrap(), oid(&f, "HEAD~2"));
    // Staged changes win over unstaged ones.
    f.git(&["add", "a.txt"]);
    f.write("b.txt", "B1\nb2\nb3\n");
    assert_eq!(repo.find_fixup_base().unwrap(), oid(&f, "HEAD~2"));
}

#[test]
fn fixup_base_refuses_ambiguous_or_empty() {
    let (f, repo) = linear();
    assert!(repo.find_fixup_base().is_err(), "no changes");
    f.write("a.txt", "x\na2\na3\n").write("b.txt", "x\nb2\nb3\n");
    let err = repo.find_fixup_base().unwrap_err().to_string();
    assert!(err.contains("several commits"), "{err}");
}

#[test]
fn fixup_base_skips_pushed_commits() {
    let (f, repo) = linear();
    // Pretend everything up to "add b" is on a remote.
    f.git(&["update-ref", "refs/remotes/origin/main", "HEAD~1"]);
    f.write("a.txt", "x\na2\na3\n");
    let err = repo.find_fixup_base().unwrap_err().to_string();
    assert!(err.contains("already on a remote"), "{err}");
    f.git(&["checkout", "--", "a.txt"]);
    f.write("c.txt", "C\n");
    assert_eq!(repo.find_fixup_base().unwrap(), oid(&f, "HEAD"));
}

#[test]
fn author_and_co_author_on_head_and_older_commits() {
    let (f, repo) = linear();
    let older = oid(&f, "HEAD~1");
    f.write("staged.txt", "keep out\n");
    f.git(&["add", "staged.txt"]);
    repo.set_commit_author(&oid(&f, "HEAD"), Some("Ann Lee <ann@example.org>"))
        .unwrap();
    assert_eq!(
        f.git(&["log", "-1", "--format=%an <%ae>"]).trim(),
        "Ann Lee <ann@example.org>"
    );
    assert!(
        f.git(&["show", "--name-only", "--format=", "HEAD"]).trim() == "c.txt",
        "staged file stays out"
    );
    assert!(f.git(&["diff", "--cached", "--name-only"]).contains("staged.txt"));
    f.git(&["reset", "-q"]);

    repo.add_co_author(&older, "Bo Ray <bo@example.org>").unwrap();
    let msg = f.git(&["log", "-1", "--format=%B", "HEAD~1"]);
    assert!(msg.contains("Co-authored-by: Bo Ray <bo@example.org>"), "{msg}");
    assert_eq!(f.git(&["log", "--format=%s"]).lines().count(), 5 - 1);
    repo.set_commit_author(&oid(&f, "HEAD~1"), None).unwrap();
    assert_eq!(f.git(&["log", "-1", "--format=%an", "HEAD~1"]).trim(), "Test User");
    assert!(repo.set_commit_author(&oid(&f, "HEAD"), Some("nobody")).is_err());
}

#[test]
fn removes_selected_lines_from_an_old_commit() {
    let (f, repo) = linear();
    let target = oid(&f, "HEAD~1");
    let diff = f.git(&["diff", "HEAD~2", "HEAD~1", "-U3", "--", "b.txt"]);
    let header = diff.lines().find(|l| l.starts_with("@@")).unwrap().to_string();
    // Hunk lines: +b1 +b2 +b3 -> drop only the middle one.
    repo.remove_from_commit(&target, "b.txt", &[HunkSelection { header, lines: vec![1] }], 3)
        .unwrap();
    assert_eq!(std::fs::read_to_string(f.path().join("b.txt")).unwrap(), "b1\nb3\n");
    assert_eq!(f.git(&["log", "--format=%s"]).lines().count(), 4);
    assert_eq!(f.git(&["status", "--porcelain"]).trim(), "");
    assert_eq!(
        f.git(&["ls-tree", "--name-only", "HEAD"]).lines().count(),
        4,
        "later commits intact"
    );
}

#[test]
fn removing_a_dependent_change_pauses_on_conflict() {
    let (f, repo) = linear();
    f.commit_file("b.txt", "b1\nb2 changed\nb3\n", "touch b");
    let diff = f.git(&["diff", "HEAD~3", "HEAD~2", "-U3", "--", "b.txt"]);
    let header = diff.lines().find(|l| l.starts_with("@@")).unwrap().to_string();
    let err = repo
        .remove_from_commit(
            &oid(&f, "HEAD~2"),
            "b.txt",
            &[HunkSelection { header, lines: vec![1] }],
            3,
        )
        .unwrap_err();
    assert!(matches!(err, gt_core::AppError::Conflict(_)), "{err:?}");
    repo.operation_action("abort").unwrap();
    assert_eq!(f.git(&["log", "--format=%s"]).lines().next(), Some("touch b"));
}

fn middle_line_of_b(f: &Fixture) -> Vec<HunkSelection> {
    let diff = f.git(&["diff", "HEAD~2", "HEAD~1", "-U3", "--", "b.txt"]);
    let header = diff.lines().find(|l| l.starts_with("@@")).unwrap().to_string();
    vec![HunkSelection { header, lines: vec![1] }]
}

#[test]
fn moves_lines_into_a_new_commit_after_the_original() {
    let (f, repo) = linear();
    let target = oid(&f, "HEAD~1");
    let picks = middle_line_of_b(&f);
    repo.move_patch(&target, "b.txt", &picks, 3, PatchDest::NewCommit("split b2".into()))
        .unwrap();
    let subjects = f.git(&["log", "--format=%s"]);
    let subjects: Vec<&str> = subjects.lines().collect();
    assert_eq!(subjects, ["add c", "split b2", "add b", "add a", "base"]);
    // Only the picked line is in the new commit, and the branch content is unchanged.
    assert_eq!(
        f.git(&["show", "--format=", "HEAD~1"])
            .matches(
                "
+b"
            )
            .count(),
        1
    );
    assert_eq!(
        std::fs::read_to_string(f.path().join("b.txt")).unwrap(),
        "b1
b2
b3
"
    );
    assert_eq!(
        f.git(&["show", "HEAD~2:b.txt"]),
        "b1
b3
"
    );
    assert_eq!(f.git(&["status", "--porcelain"]).trim(), "");
    assert!(repo
        .move_patch(&target, "b.txt", &picks, 3, PatchDest::NewCommit("  ".into()))
        .is_err());
}

#[test]
fn moves_lines_into_the_index() {
    let (f, repo) = linear();
    let picks = middle_line_of_b(&f);
    repo.move_patch(&oid(&f, "HEAD~1"), "b.txt", &picks, 3, PatchDest::Index)
        .unwrap();
    assert_eq!(
        f.git(&["show", "HEAD~1:b.txt"]),
        "b1
b3
"
    );
    assert_eq!(f.git(&["status", "--porcelain"]).trim(), "M  b.txt");
    assert_eq!(
        std::fs::read_to_string(f.path().join("b.txt")).unwrap(),
        "b1
b2
b3
"
    );
}

#[test]
fn worktrees_list_add_remove() {
    let (f, repo) = linear();
    let dir = f
        .path()
        .with_file_name(format!("{}-wt", f.path().file_name().unwrap().to_string_lossy()));
    let path = dir.display().to_string();
    repo.add_worktree(&path, None, Some("feature")).unwrap();
    let list = repo.worktrees().unwrap();
    assert_eq!(list.len(), 2);
    assert!(list[0].current && list[0].branch.as_deref() == Some("main"));
    assert_eq!(list[1].branch.as_deref(), Some("feature"));
    assert!(repo.add_worktree(&path, None, None).is_err());
    assert!(repo.remove_worktree(&list[0].path, false).is_err(), "main tree stays");
    repo.remove_worktree(&list[1].path, false).unwrap();
    assert_eq!(repo.worktrees().unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

// ---- stacked branches ----

/// main: base <- a <- b <- c, with branches `s1` at b and `s2` at a (a stack below `main`).
fn stacked() -> (Fixture, Repo) {
    let (f, repo) = linear();
    f.git(&["branch", "s1", "HEAD~1"]);
    f.git(&["branch", "s2", "HEAD~2"]);
    (f, repo)
}

#[test]
fn stack_lists_branches_below_head_oldest_first() {
    let (f, repo) = stacked();
    f.git(&["branch", "same-as-head"]);
    let names: Vec<String> = repo.stack().unwrap().into_iter().map(|b| b.name).collect();
    assert_eq!(names, ["s2", "s1"]);
    // Everything pushed: nothing is in the unpushed range any more.
    f.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    assert!(repo.stack().unwrap().is_empty());
}

#[test]
fn reword_moves_stacked_branches_with_their_commits() {
    let (f, repo) = stacked();
    repo.edit_commit(&oid(&f, "s2"), "reword", Some("renamed a")).unwrap();
    // s2 follows the rewritten commit, and s1 sits on top of it.
    assert_eq!(f.git(&["log", "-1", "--format=%s", "s2"]).trim(), "renamed a");
    assert_eq!(oid(&f, "s1^"), oid(&f, "s2"));
    assert_eq!(oid(&f, "HEAD~2"), oid(&f, "s2"));
    assert_eq!(oid(&f, "HEAD~1"), oid(&f, "s1"));
}

#[test]
fn squash_and_drop_keep_stacked_branches_sensible() {
    let (f, repo) = stacked();
    // Squash b into a: s1 (at b) lands on the combined commit, s2 (at a) too.
    repo.edit_commit(&oid(&f, "s1"), "squash", None).unwrap();
    assert_eq!(oid(&f, "s1"), oid(&f, "s2"));
    assert_eq!(oid(&f, "HEAD~1"), oid(&f, "s1"));
}

#[test]
fn rebase_onto_carries_the_stack() {
    let (f, repo) = stacked();
    f.git(&["checkout", "-q", "-b", "newbase", "main~3"]);
    f.commit_file("n.txt", "n\n", "new base work");
    f.git(&["switch", "-q", "main"]);
    repo.rebase_onto_base("newbase", &oid(&f, "main~3")).unwrap();
    assert_eq!(oid(&f, "s1"), oid(&f, "HEAD~1"));
    assert_eq!(oid(&f, "s2"), oid(&f, "HEAD~2"));
    f.git(&["merge-base", "--is-ancestor", "newbase", "s2"]);
}

#[test]
fn pushes_the_whole_stack_with_force() {
    let (f, repo) = stacked();
    let remote = f.path().with_file_name(format!(
        "{}-remote.git",
        f.path().file_name().unwrap().to_string_lossy()
    ));
    std::process::Command::new("git")
        .args(["init", "-q", "--bare"])
        .arg(&remote)
        .status()
        .unwrap();
    f.git(&["remote", "add", "origin", &remote.display().to_string()]);
    for b in ["main", "s1", "s2"] {
        f.git(&["push", "-q", "-u", "origin", b]);
    }
    f.git(&["config", "push.default", "upstream"]);
    // Rewriting the oldest commit moves all three branches; none can fast-forward now.
    repo.edit_commit(&oid(&f, "s2"), "reword", Some("a, reworded")).unwrap();
    assert!(repo.stack().unwrap().iter().all(|b| b.needs_push));
    let ctl = gt_git::OpControl::new(Default::default(), |_| {});
    assert!(
        repo.push_stack(false, &ctl).is_err(),
        "a plain push cannot rewrite remote history"
    );
    assert_eq!(repo.push_stack(true, &ctl).unwrap(), 3);
    for b in ["main", "s1", "s2"] {
        let theirs = f.git(&["--git-dir", &remote.display().to_string(), "rev-parse", b]);
        assert_eq!(theirs.trim(), oid(&f, b), "{b}");
    }
    assert!(repo.stack().unwrap().iter().all(|b| !b.needs_push));
    let _ = std::fs::remove_dir_all(remote);
}
