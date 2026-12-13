//! History rewriting against real git: one-off actions, the interactive todo, fixups, cherry-pick, revert.

use gt_core::{AppError, TodoAction};
use gt_git::runner::CommandLog;
use gt_git::{Git, Repo};
use gt_testkit::Fixture;

fn open(f: &Fixture) -> Repo {
    let git = Git::new(None, CommandLog::default()).expect("git available");
    Repo::open(git, f.path()).expect("open repo")
}

fn subjects(f: &Fixture) -> Vec<String> {
    f.git(&["log", "--format=%s"]).lines().map(String::from).collect()
}

/// base <- a <- b <- c, each touching its own file.
fn linear() -> (Fixture, Repo) {
    let f = Fixture::new();
    f.commit_file("base.txt", "base\n", "base");
    f.commit_file("a.txt", "a\n", "add a");
    f.commit_file("b.txt", "b\n", "add b");
    f.commit_file("c.txt", "c\n", "add c");
    let repo = open(&f);
    (f, repo)
}

fn oid(f: &Fixture, rev: &str) -> String {
    f.git(&["rev-parse", rev]).trim().to_string()
}

fn backups(f: &Fixture) -> usize {
    f.git(&["for-each-ref", "refs/lazier-git/backup/"]).lines().count()
}

#[test]
fn plan_lists_the_range_oldest_first() {
    let (f, repo) = linear();
    let plan = repo.rebase_plan(&oid(&f, "HEAD~1")).unwrap();
    let s: Vec<_> = plan.iter().map(|i| i.subject.as_str()).collect();
    assert_eq!(s, ["add b", "add c"]);
    assert!(plan.iter().all(|i| i.action == TodoAction::Pick));
    // The root commit has no parent to exclude; the range is the whole history.
    assert_eq!(repo.rebase_plan(&oid(&f, "HEAD~3")).unwrap().len(), 4);
}

#[test]
fn plan_refuses_merges_and_foreign_commits() {
    let f = Fixture::new();
    f.commit_file("base.txt", "base\n", "base");
    f.git(&["switch", "-c", "side"]);
    f.commit_file("s.txt", "s\n", "side");
    f.git(&["switch", "main"]);
    f.commit_file("m.txt", "m\n", "main");
    f.git(&["merge", "--no-ff", "-m", "merge side", "side"]);
    let repo = open(&f);
    let err = repo.rebase_plan(&oid(&f, "HEAD~2")).unwrap_err();
    assert!(matches!(err, AppError::InvalidArgument(_)), "{err:?}");
    // A commit on the other branch is reachable from HEAD here, but a not-yet-merged one is not.
    f.git(&["switch", "-c", "other", "HEAD~1"]);
    f.commit_file("o.txt", "o\n", "other");
    f.git(&["switch", "main"]);
    assert!(repo.rebase_plan(&oid(&f, "other")).is_err());
}

#[test]
fn drop_removes_a_middle_commit_and_keeps_a_backup() {
    let (f, repo) = linear();
    let before = oid(&f, "HEAD");
    repo.edit_commit(&oid(&f, "HEAD~1"), "drop", None).unwrap();
    assert_eq!(subjects(&f), ["add c", "add a", "base"]);
    assert!(!f.path().join("b.txt").exists());
    assert_eq!(backups(&f), 1);
    let kept = f.git(&["for-each-ref", "--format=%(objectname)", "refs/lazier-git/backup/"]);
    assert_eq!(kept.trim(), before);
}

#[test]
fn squash_and_fixup_meld_into_the_older_neighbour() {
    let (f, repo) = linear();
    repo.edit_commit(&oid(&f, "HEAD"), "fixup", None).unwrap();
    assert_eq!(subjects(&f), ["add b", "add a", "base"]);
    assert!(f.path().join("c.txt").exists(), "fixup keeps the changes");

    repo.edit_commit(&oid(&f, "HEAD"), "squash", None).unwrap();
    assert_eq!(subjects(&f), ["add a", "base"]);
    let body = f.git(&["log", "-1", "--format=%B"]);
    assert!(
        body.contains("add a") && body.contains("add b"),
        "squash combines messages: {body}"
    );
    assert!(f.path().join("b.txt").exists());
}

#[test]
fn reword_changes_only_the_message() {
    let (f, repo) = linear();
    repo.edit_commit(&oid(&f, "HEAD~1"), "reword", Some("add b, properly\n\nWith a body."))
        .unwrap();
    assert_eq!(subjects(&f), ["add c", "add b, properly", "add a", "base"]);
    assert!(f.git(&["log", "--format=%B", "-n1", "HEAD~1"]).contains("With a body."));
    assert_eq!(repo.status().unwrap().operation, None);
    // An empty message is refused before anything is touched.
    assert!(repo.edit_commit(&oid(&f, "HEAD"), "reword", Some("  ")).is_err());
}

#[test]
fn reword_survives_a_message_with_quotes() {
    let (f, repo) = linear();
    repo.edit_commit(&oid(&f, "HEAD"), "reword", Some("it's \"quoted\" $HOME `x`"))
        .unwrap();
    assert_eq!(subjects(&f)[0], "it's \"quoted\" $HOME `x`");
}

#[test]
fn move_up_and_down_reorder_commits() {
    let (f, repo) = linear();
    repo.edit_commit(&oid(&f, "HEAD~1"), "move_up", None).unwrap();
    assert_eq!(subjects(&f), ["add b", "add c", "add a", "base"]);
    repo.edit_commit(&oid(&f, "HEAD"), "move_down", None).unwrap();
    assert_eq!(subjects(&f), ["add c", "add b", "add a", "base"]);
    assert!(
        repo.edit_commit(&oid(&f, "HEAD"), "move_up", None).is_err(),
        "HEAD cannot move further up"
    );
    assert!(
        repo.edit_commit(&oid(&f, "HEAD~3"), "squash", None).is_err(),
        "the root has nothing below it"
    );
}

#[test]
fn edit_pauses_the_rebase_for_amending() {
    let (f, repo) = linear();
    repo.edit_commit(&oid(&f, "HEAD~1"), "edit", None).unwrap();
    assert_eq!(repo.status().unwrap().operation.as_deref(), Some("rebasing"));
    f.write("b.txt", "b changed\n");
    f.git(&["commit", "-a", "--amend", "--no-edit"]);
    repo.operation_action("continue").unwrap();
    assert_eq!(repo.status().unwrap().operation, None);
    assert_eq!(subjects(&f), ["add c", "add b", "add a", "base"]);
    assert_eq!(std::fs::read_to_string(f.path().join("b.txt")).unwrap(), "b changed\n");
}

#[test]
fn conflicting_drop_pauses_and_can_be_aborted() {
    let f = Fixture::new();
    f.commit_file("f.txt", "1\n", "one");
    f.commit_file("f.txt", "2\n", "two");
    f.commit_file("f.txt", "3\n", "three");
    let repo = open(&f);
    let tip = oid(&f, "HEAD");
    let err = repo.edit_commit(&oid(&f, "HEAD~1"), "drop", None).unwrap_err();
    assert!(matches!(err, AppError::Conflict(_)), "{err:?}");
    assert_eq!(repo.status().unwrap().operation.as_deref(), Some("rebasing"));
    repo.operation_action("abort").unwrap();
    assert_eq!(oid(&f, "HEAD"), tip, "abort restores the original history");
}

#[test]
fn dirty_worktree_is_autostashed() {
    let (f, repo) = linear();
    f.write("c.txt", "c edited\n");
    repo.edit_commit(&oid(&f, "HEAD~2"), "reword", Some("add a again"))
        .unwrap();
    assert_eq!(subjects(&f)[2], "add a again");
    assert_eq!(std::fs::read_to_string(f.path().join("c.txt")).unwrap(), "c edited\n");
}

#[test]
fn interactive_todo_reorders_and_validates() {
    let (f, repo) = linear();
    let start = oid(&f, "HEAD~2");
    let mut plan = repo.rebase_plan(&start).unwrap();
    plan.reverse();
    plan[0].action = TodoAction::Reword;
    plan[0].message = Some("add c first".into());
    repo.rebase_interactive(&start, &plan).unwrap();
    assert_eq!(subjects(&f), ["add a", "add b", "add c first", "base"]);

    // Omitting a commit, or opening with a squash, is refused up front.
    let start = oid(&f, "HEAD~1");
    let mut plan = repo.rebase_plan(&start).unwrap();
    let short = vec![plan[0].clone()];
    assert!(repo.rebase_interactive(&start, &short).is_err());
    plan[0].action = TodoAction::Squash;
    assert!(repo.rebase_interactive(&start, &plan).is_err());
}

#[test]
fn amend_old_commit_folds_staged_changes_in() {
    let (f, repo) = linear();
    assert!(repo.amend_old_commit(&oid(&f, "HEAD~1")).is_err(), "nothing staged");
    f.write("a.txt", "a amended\n");
    f.git(&["add", "a.txt"]);
    repo.amend_old_commit(&oid(&f, "HEAD~2")).unwrap();
    assert_eq!(subjects(&f), ["add c", "add b", "add a", "base"]);
    assert_eq!(f.git(&["show", "HEAD~2:a.txt"]), "a amended\n");
}

#[test]
fn fixup_commit_then_autosquash() {
    let (f, repo) = linear();
    f.write("a.txt", "a fixed\n");
    f.git(&["add", "a.txt"]);
    let a = oid(&f, "HEAD~2");
    repo.create_fixup(&a, "fixup").unwrap();
    assert!(subjects(&f)[0].starts_with("fixup! add a"));
    repo.autosquash(&a).unwrap();
    assert_eq!(subjects(&f), ["add c", "add b", "add a", "base"]);
    assert_eq!(f.git(&["show", "HEAD~2:a.txt"]), "a fixed\n");
}

#[test]
fn cherry_pick_applies_in_order_and_pauses_on_conflict() {
    let f = Fixture::new();
    f.commit_file("f.txt", "base\n", "base");
    f.git(&["switch", "-c", "feat"]);
    f.commit_file("x.txt", "x\n", "feat x");
    f.commit_file("y.txt", "y\n", "feat y");
    f.commit_file("f.txt", "feat\n", "feat f");
    f.git(&["switch", "main"]);
    f.commit_file("f.txt", "main\n", "main f");
    let repo = open(&f);

    repo.cherry_pick(&[oid(&f, "feat~2"), oid(&f, "feat~1")]).unwrap();
    assert_eq!(subjects(&f)[..2], ["feat y", "feat x"]);

    let err = repo.cherry_pick(&[oid(&f, "feat")]).unwrap_err();
    assert!(matches!(err, AppError::Conflict(_)), "{err:?}");
    assert_eq!(repo.status().unwrap().operation.as_deref(), Some("cherry-picking"));
    repo.operation_action("abort").unwrap();
    assert_eq!(repo.status().unwrap().operation, None);
    assert_eq!(subjects(&f)[0], "feat y");
}

#[test]
fn revert_adds_an_inverse_commit() {
    let (f, repo) = linear();
    repo.revert(&[oid(&f, "HEAD~1")]).unwrap();
    assert_eq!(subjects(&f)[0], "Revert \"add b\"");
    assert!(!f.path().join("b.txt").exists());
    assert!(f.path().join("c.txt").exists());
}

#[test]
fn history_edits_refuse_while_another_operation_is_paused() {
    let f = Fixture::new();
    f.commit_file("f.txt", "1\n", "one");
    f.commit_file("f.txt", "2\n", "two");
    f.commit_file("f.txt", "3\n", "three");
    let repo = open(&f);
    let _ = repo.edit_commit(&oid(&f, "HEAD~1"), "drop", None);
    assert!(repo.edit_commit(&oid(&f, "HEAD"), "reword", Some("x")).is_err());
    assert!(repo.cherry_pick(&[oid(&f, "HEAD")]).is_err());
    repo.operation_action("abort").unwrap();
}

#[test]
fn commit_message_returns_subject_and_body() {
    let (f, repo) = linear();
    repo.edit_commit(&oid(&f, "HEAD"), "reword", Some("title\n\nbody line"))
        .unwrap();
    assert_eq!(repo.commit_message("HEAD").unwrap(), "title\n\nbody line");
}

#[test]
fn rebase_onto_base_lifts_a_stack_off_its_branch() {
    // main: base; feat1 (a) -> feat2 (b) -> topic work (c, d). Move only c and d onto main.
    let f = Fixture::new();
    f.commit_file("base.txt", "base\n", "base");
    f.git(&["switch", "-c", "feat"]);
    f.commit_file("a.txt", "a\n", "feat a");
    f.commit_file("b.txt", "b\n", "feat b");
    f.commit_file("c.txt", "c\n", "topic c");
    f.commit_file("d.txt", "d\n", "topic d");
    f.git(&["switch", "main"]);
    f.commit_file("m.txt", "m\n", "main m");
    f.git(&["switch", "feat"]);
    let repo = open(&f);
    let base = oid(&f, "feat~2");
    repo.rebase_onto_base("main", &base).unwrap();
    assert_eq!(subjects(&f), ["topic d", "topic c", "main m", "base"]);
    assert_eq!(backups(&f), 1);
}

#[test]
fn rebase_onto_base_refuses_a_foreign_base() {
    let f = Fixture::new();
    f.commit_file("base.txt", "base\n", "base");
    f.git(&["switch", "-c", "other"]);
    f.commit_file("o.txt", "o\n", "other");
    f.git(&["switch", "main"]);
    f.commit_file("m.txt", "m\n", "main m");
    let repo = open(&f);
    assert!(repo.rebase_onto_base("main", &oid(&f, "other")).is_err());
}

#[test]
fn move_commits_to_a_new_branch() {
    let (f, repo) = linear();
    let tip = oid(&f, "HEAD");
    repo.move_commits_to_branch(&oid(&f, "HEAD~1"), "topic").unwrap();
    assert_eq!(f.git(&["branch", "--show-current"]).trim(), "topic");
    assert_eq!(
        subjects(&f),
        ["add c", "add b", "add a", "base"],
        "commits keep their ids on the new branch"
    );
    assert_eq!(oid(&f, "topic"), tip);
    assert_eq!(
        f.git(&["log", "--format=%s", "main"]).lines().collect::<Vec<_>>(),
        ["add a", "base"]
    );
    assert!(
        repo.move_commits_to_branch(&oid(&f, "HEAD"), "topic").is_err(),
        "name already taken"
    );
    assert!(repo.move_commits_to_branch(&oid(&f, "HEAD"), "bad name").is_err());
    f.git(&["switch", "--detach", "HEAD"]);
    assert!(
        repo.move_commits_to_branch(&oid(&f, "HEAD"), "x").is_err(),
        "detached HEAD"
    );
}
