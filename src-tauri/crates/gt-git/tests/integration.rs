use gt_core::ChangeKind;
use gt_git::runner::CommandLog;
use gt_git::{Git, Repo};
use gt_testkit::Fixture;

fn open(f: &Fixture) -> Repo {
    let git = Git::new(None, CommandLog::default()).expect("git available");
    Repo::open(git, f.path()).expect("open repo")
}

#[test]
fn status_on_unborn_branch_lists_untracked() {
    let f = Fixture::new();
    f.write("a.txt", "hi");
    let s = open(&f).status().unwrap();
    assert_eq!(s.branch.head.as_deref(), Some("main"));
    assert_eq!(s.branch.oid, None);
    assert_eq!(s.entries.len(), 1);
    assert_eq!(s.entries[0].unstaged, Some(ChangeKind::Untracked));
}

#[test]
fn stage_commit_roundtrip() {
    let f = Fixture::new();
    f.commit_file("a.txt", "one\n", "init");
    f.write("a.txt", "two\n").write("dir/b.txt", "new\n");
    let repo = open(&f);

    let s = repo.status().unwrap();
    assert_eq!(s.entries.len(), 2);

    repo.stage(&["a.txt".into(), "dir/b.txt".into()]).unwrap();
    let s = repo.status().unwrap();
    assert!(s.entries.iter().all(|e| e.staged.is_some() && e.unstaged.is_none()));

    repo.unstage(&["dir/b.txt".into()]).unwrap();
    let s = repo.status().unwrap();
    let b = s.entries.iter().find(|e| e.path == "dir/b.txt").unwrap();
    assert_eq!(b.staged, None);

    repo.commit("update a", "").unwrap();
    let s = repo.status().unwrap();
    assert_eq!(s.entries.len(), 1);
    assert_eq!(s.entries[0].path, "dir/b.txt");
}

#[test]
fn empty_commit_summary_rejected() {
    let f = Fixture::new();
    assert!(open(&f).commit("  ", "").is_err());
}

#[test]
fn not_a_repo_is_classified() {
    let dir = std::env::temp_dir().join(format!("lazier-git-notrepo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let git = Git::new(None, CommandLog::default()).unwrap();
    let err = Repo::open(git, &dir).err().expect("should fail");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(matches!(err, gt_core::AppError::NotARepo(_)), "{err:?}");
}

#[test]
fn command_log_records_commands() {
    let f = Fixture::new();
    let repo = open(&f);
    repo.status().unwrap();
    let log = repo.git().log().snapshot();
    assert!(log.iter().any(|r| r.argv.get(1).map(String::as_str) == Some("status")));
}

#[test]
fn diff_staged_unstaged_untracked_and_commit() {
    use gt_core::{DiffSpec, LineKind};
    let f = Fixture::new();
    f.commit_file("a.txt", "one\ntwo\n", "init");
    f.write("a.txt", "one\nTWO\n").write("new.txt", "x\ny\n");
    let repo = open(&f);

    let d = repo.diff(&DiffSpec::Unstaged { path: "a.txt".into() }).unwrap();
    assert!(d.hunks[0]
        .lines
        .iter()
        .any(|l| l.kind == LineKind::Add && l.text == "TWO"));

    let d = repo.diff(&DiffSpec::Unstaged { path: "new.txt".into() }).unwrap();
    assert_eq!(d.hunks[0].lines.len(), 2);

    repo.stage(&["a.txt".into()]).unwrap();
    let d = repo.diff(&DiffSpec::Staged { path: "a.txt".into() }).unwrap();
    assert_eq!(d.hunks.len(), 1);
    repo.commit("edit", "").unwrap();

    let log = repo.log_page(0, 10, None).unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].subject, "edit");
    assert!(log[0].refs.iter().any(|r| r.contains("main")));
    let files = repo.commit_files(&log[0].oid).unwrap();
    assert_eq!(files.len(), 1);
    assert!(files[0].additions.is_some() && files[0].deletions.is_some());
    let d = repo
        .diff(&DiffSpec::Commit {
            oid: log[0].oid.clone(),
            path: "a.txt".into(),
        })
        .unwrap();
    assert_eq!(d.hunks.len(), 1);
    // root commit has files too
    assert_eq!(repo.commit_files(&log[1].oid).unwrap().len(), 1);

    assert_eq!(repo.log_page(0, 10, Some("INIT")).unwrap().len(), 1);
}

#[test]
fn log_on_unborn_branch_is_empty() {
    let f = Fixture::new();
    assert!(open(&f).log_page(0, 10, None).unwrap().is_empty());
}

#[test]
fn branch_lifecycle() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "init");
    let repo = open(&f);
    repo.create_branch("feature", None, true).unwrap();
    assert!(repo
        .branches()
        .unwrap()
        .iter()
        .any(|b| b.name == "feature" && b.current));
    repo.checkout("main", false).unwrap();
    repo.rename_branch("feature", "feat2").unwrap();
    repo.delete_branch("feat2", false).unwrap();
    assert_eq!(repo.branches().unwrap().len(), 1);
    assert!(repo.checkout("--force", false).is_err());
    assert!(repo.create_branch("-x", None, false).is_err());
}

#[test]
fn discard_restores_and_removes() {
    let f = Fixture::new();
    f.commit_file("a.txt", "one\n", "init");
    f.write("a.txt", "changed\n").write("u.txt", "temp\n");
    let repo = open(&f);
    repo.discard(&["a.txt".into(), "u.txt".into()]).unwrap();
    assert!(repo.status().unwrap().entries.is_empty());
    assert_eq!(std::fs::read_to_string(f.path().join("a.txt")).unwrap(), "one\n");
}

#[test]
fn amend_rewrites_last_commit() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "first");
    let repo = open(&f);
    repo.commit_with("renamed", "", true).unwrap();
    let log = repo.log_page(0, 10, None).unwrap();
    assert_eq!((log.len(), log[0].subject.as_str()), (1, "renamed"));
}

#[test]
fn push_pull_fetch_against_local_bare_remote() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "init");
    let bare = std::env::temp_dir().join(format!("lazier-git-bare-{}.git", std::process::id()));
    let _ = std::fs::remove_dir_all(&bare);
    std::process::Command::new("git")
        .args(["init", "--bare", "-b", "main"])
        .arg(&bare)
        .output()
        .unwrap();
    f.git(&["remote", "add", "origin", bare.to_str().unwrap()]);
    let repo = open(&f);
    repo.push(false).unwrap();
    let s = repo.status().unwrap();
    assert_eq!(s.branch.upstream.as_deref(), Some("origin/main"));
    repo.fetch().unwrap();
    repo.pull().unwrap();
    f.commit_file("b.txt", "2", "second");
    assert_eq!(repo.status().unwrap().branch.ahead, 1);
    repo.push(false).unwrap();
    assert_eq!(repo.status().unwrap().branch.ahead, 0);
    let _ = std::fs::remove_dir_all(&bare);
}

#[test]
fn init_turns_plain_directory_into_repo() {
    let dir = std::env::temp_dir().join(format!("lazier-git-init-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = Git::new(None, CommandLog::default()).unwrap();
    assert!(Repo::open(git.clone(), &dir).is_err());
    let repo = Repo::init(git, &dir).unwrap();
    assert!(repo.status().unwrap().entries.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        Repo::init(Git::new(None, CommandLog::default()).unwrap(), &dir).is_err(),
        "missing dir"
    );
}

#[test]
fn diff_options_control_context_and_whitespace() {
    use gt_core::{DiffOptions, DiffSpec, LineKind};
    let f = Fixture::new();
    f.commit_file("a.txt", "1\n2\n3\n4\n5\n6\n7\n", "init");
    f.write("a.txt", "1\n2\n3\n4 \n5\n6\n7x\n");
    let repo = open(&f);
    let spec = DiffSpec::Unstaged { path: "a.txt".into() };

    let changed = |d: &gt_core::FileDiff| {
        d.hunks
            .iter()
            .flat_map(|h| &h.lines)
            .filter(|l| l.kind != LineKind::Context)
            .count()
    };
    let ctx = |d: &gt_core::FileDiff| {
        d.hunks
            .iter()
            .flat_map(|h| &h.lines)
            .filter(|l| l.kind == LineKind::Context)
            .count()
    };

    let none = repo
        .diff_with(
            &spec,
            &DiffOptions {
                context: 0,
                ignore_whitespace: false,
            },
        )
        .unwrap();
    assert_eq!(ctx(&none), 0);
    assert_eq!(changed(&none), 4);

    // Whitespace-only change on line 4 disappears; the real change on line 7 stays.
    let ws = repo
        .diff_with(
            &spec,
            &DiffOptions {
                context: 0,
                ignore_whitespace: true,
            },
        )
        .unwrap();
    assert_eq!(changed(&ws), 2);
}

#[test]
fn no_verify_skips_failing_hook() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "init");
    let hook = f.path().join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\necho blocked >&2\nexit 1\n").unwrap();
    // git skips a hook that is not executable; Windows has no such bit.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    f.write("a.txt", "2");
    f.git(&["add", "a.txt"]);
    let repo = open(&f);
    assert!(repo.commit_opts("with hook", "", false, false).is_err());
    repo.commit_opts("without hook", "", false, true).unwrap();
    assert_eq!(repo.log_page(0, 10, None).unwrap()[0].subject, "without hook");
}

#[test]
fn checkout_autostash_carries_changes_across_branches() {
    let f = Fixture::new();
    f.commit_file("a.txt", "base\n", "init");
    let repo = open(&f);
    repo.create_branch("other", None, false).unwrap();
    f.write("a.txt", "dirty\n").write("u.txt", "untracked\n");

    repo.checkout_autostash("other", false).unwrap();
    let s = repo.status().unwrap();
    assert_eq!(s.branch.head.as_deref(), Some("other"));
    assert_eq!(s.entries.len(), 2, "changes re-applied");
    assert_eq!(std::fs::read_to_string(f.path().join("a.txt")).unwrap(), "dirty\n");
    assert!(f.git(&["stash", "list"]).is_empty(), "no leftover stash");
}

#[test]
fn checkout_autostash_on_clean_tree_does_not_pop_foreign_stash() {
    let f = Fixture::new();
    f.commit_file("a.txt", "base\n", "init");
    f.write("a.txt", "mine\n");
    f.git(&["stash"]);
    let repo = open(&f);
    repo.create_branch("other", None, false).unwrap();
    repo.checkout_autostash("other", false).unwrap();
    assert_eq!(
        f.git(&["stash", "list"]).lines().count(),
        1,
        "pre-existing stash untouched"
    );
}

#[test]
fn checkout_autostash_failure_restores_changes() {
    let f = Fixture::new();
    f.commit_file("a.txt", "base\n", "init");
    f.write("a.txt", "dirty\n");
    let repo = open(&f);
    assert!(repo.checkout_autostash("missing", false).is_err());
    assert_eq!(std::fs::read_to_string(f.path().join("a.txt")).unwrap(), "dirty\n");
    assert!(f.git(&["stash", "list"]).is_empty());
}

#[test]
fn stash_push_list_pop_drop() {
    let f = Fixture::new();
    f.commit_file("a.txt", "one\n", "init");
    f.write("a.txt", "two\n").write("u.txt", "untracked\n");
    let repo = open(&f);

    repo.stash_push("wip", true).unwrap();
    assert!(repo.status().unwrap().entries.is_empty());
    let list = repo.stashes().unwrap();
    assert_eq!(list.len(), 1);
    assert!(list[0].message.contains("wip"));

    repo.stash_apply(0).unwrap();
    assert_eq!(repo.status().unwrap().entries.len(), 2);
    assert_eq!(repo.stashes().unwrap().len(), 1, "apply keeps the stash");

    f.git(&["checkout", "--", "."]);
    f.git(&["clean", "-fd"]);
    repo.stash_pop(0).unwrap();
    assert!(repo.stashes().unwrap().is_empty());

    repo.stash_push("", false).unwrap();
    repo.stash_drop(0).unwrap();
    assert!(repo.stashes().unwrap().is_empty());
}

#[test]
fn tags_create_list_delete() {
    let f = Fixture::new();
    f.commit_file("a.txt", "one\n", "init");
    let repo = open(&f);
    repo.create_tag("v1", None, "").unwrap();
    repo.create_tag("v2", None, "release two").unwrap();
    let tags = repo.tags().unwrap();
    assert_eq!(tags.len(), 2);
    assert!(tags.iter().find(|t| t.name == "v2").unwrap().annotated);
    assert!(!tags.iter().find(|t| t.name == "v1").unwrap().annotated);
    let head = f.git(&["rev-parse", "HEAD"]);
    assert!(
        tags.iter().all(|t| t.oid == head.trim()),
        "annotated tags peel to the commit"
    );
    repo.delete_tag("v1").unwrap();
    assert_eq!(repo.tags().unwrap().len(), 1);
    assert!(repo.create_tag("-bad", None, "").is_err());
}

#[test]
fn merge_modes_and_conflict_abort() {
    let f = Fixture::new();
    f.commit_file("a.txt", "base\n", "init");
    f.git(&["switch", "-c", "feat"]);
    f.commit_file("b.txt", "feat\n", "feat commit");
    f.git(&["switch", "main"]);
    let repo = open(&f);

    repo.merge("feat", "no-ff").unwrap();
    let parents = f.git(&["rev-list", "--parents", "-n1", "HEAD"]);
    assert_eq!(parents.split_whitespace().count(), 3, "merge commit has two parents");
    assert!(repo.merge("feat", "bogus").is_err());

    // Conflict: both sides edit a.txt.
    f.git(&["switch", "-c", "left"]);
    f.commit_file("a.txt", "left\n", "left");
    f.git(&["switch", "main"]);
    f.commit_file("a.txt", "main\n", "main");
    let err = repo.merge("left", "ff").unwrap_err();
    assert!(matches!(err, gt_core::AppError::Conflict(_)), "{err:?}");
    assert_eq!(repo.status().unwrap().operation.as_deref(), Some("merging"));
    repo.merge_abort().unwrap();
    assert_eq!(repo.status().unwrap().operation, None);
}

#[test]
fn hard_reset_keeps_a_backup_ref() {
    let f = Fixture::new();
    f.commit_file("a.txt", "one\n", "first");
    f.commit_file("a.txt", "two\n", "second");
    let before = f.git(&["rev-parse", "HEAD"]);
    let repo = open(&f);

    repo.reset("HEAD~1", "hard").unwrap();
    assert_eq!(std::fs::read_to_string(f.path().join("a.txt")).unwrap(), "one\n");
    let refs = f.git(&["for-each-ref", "--format=%(objectname)", "refs/lazier-git/backup/"]);
    assert_eq!(refs.trim(), before.trim());

    repo.reset("HEAD", "soft").unwrap();
    assert!(repo.reset("HEAD", "weird").is_err());
}

fn hunk_of(repo: &Repo, path: &str, ctx: u32) -> gt_core::Hunk {
    let opts = gt_core::DiffOptions {
        context: ctx,
        ignore_whitespace: false,
    };
    repo.diff_with(&gt_core::DiffSpec::Unstaged { path: path.into() }, &opts)
        .unwrap()
        .hunks
        .remove(0)
}

fn pick(h: &gt_core::Hunk, lines: &[u32]) -> Vec<gt_core::HunkSelection> {
    vec![gt_core::HunkSelection {
        header: h.header.clone(),
        lines: lines.to_vec(),
    }]
}

#[test]
fn stage_and_unstage_individual_lines() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1\n2\n3\n4\n5\n", "init");
    f.write("a.txt", "1\nTWO\n3\n4\nFIVE\n6\n");
    let repo = open(&f);
    let h = hunk_of(&repo, "a.txt", 3);
    // Find the indices of '+TWO' and '-2' only.
    let idx =
        |kind: gt_core::LineKind, t: &str| h.lines.iter().position(|l| l.kind == kind && l.text == t).unwrap() as u32;
    let sel = [idx(gt_core::LineKind::Del, "2"), idx(gt_core::LineKind::Add, "TWO")];

    repo.apply_selection("a.txt", &pick(&h, &sel), true, 3).unwrap();
    assert_eq!(
        f.git(&["show", ":a.txt"]),
        "1\nTWO\n3\n4\n5\n",
        "only the chosen change is staged"
    );
    assert_eq!(
        std::fs::read_to_string(f.path().join("a.txt")).unwrap(),
        "1\nTWO\n3\n4\nFIVE\n6\n",
        "worktree untouched"
    );

    // Unstage just that change again.
    let staged = repo
        .diff_with(
            &gt_core::DiffSpec::Staged { path: "a.txt".into() },
            &gt_core::DiffOptions::default(),
        )
        .unwrap();
    let sh = &staged.hunks[0];
    let all: Vec<u32> = (0..sh.lines.len() as u32).collect();
    let picks = vec![gt_core::HunkSelection {
        header: sh.header.clone(),
        lines: all,
    }];
    repo.apply_selection("a.txt", &picks, false, 3).unwrap();
    assert_eq!(f.git(&["show", ":a.txt"]), "1\n2\n3\n4\n5\n");
}

#[test]
fn partial_unstage_leaves_other_lines_staged() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1\n2\n3\n", "init");
    f.write("a.txt", "1\nA\n2\nB\n3\n");
    f.git(&["add", "a.txt"]);
    let repo = open(&f);
    let staged = repo
        .diff_with(
            &gt_core::DiffSpec::Staged { path: "a.txt".into() },
            &gt_core::DiffOptions::default(),
        )
        .unwrap();
    let sh = &staged.hunks[0];
    let b = sh.lines.iter().position(|l| l.text == "B").unwrap() as u32;
    repo.apply_selection(
        "a.txt",
        &[gt_core::HunkSelection {
            header: sh.header.clone(),
            lines: vec![b],
        }],
        false,
        3,
    )
    .unwrap();
    assert_eq!(f.git(&["show", ":a.txt"]), "1\nA\n2\n3\n");
}

#[test]
fn crlf_and_missing_final_newline_survive() {
    let f = Fixture::new();
    f.commit_file("c.txt", "a\r\nb\r\nc", "init");
    f.write("c.txt", "a\r\nB\r\nc\r\nd");
    let repo = open(&f);
    let h = hunk_of(&repo, "c.txt", 3);
    let all: Vec<u32> = (0..h.lines.len() as u32).collect();
    repo.apply_selection("c.txt", &pick(&h, &all), true, 3).unwrap();
    assert_eq!(f.git(&["show", ":c.txt"]), "a\r\nB\r\nc\r\nd");
    assert!(repo.status().unwrap().entries.iter().all(|e| e.unstaged.is_none()));
}

#[test]
fn partial_stage_of_untracked_file() {
    let f = Fixture::new();
    f.commit_file("a.txt", "x\n", "init");
    f.write("new.txt", "one\ntwo\nthree\n");
    let repo = open(&f);
    let h = repo
        .diff_with(
            &gt_core::DiffSpec::Unstaged { path: "new.txt".into() },
            &gt_core::DiffOptions::default(),
        )
        .unwrap()
        .hunks
        .remove(0);
    repo.apply_selection("new.txt", &pick(&h, &[0, 1]), true, 3).unwrap();
    assert_eq!(f.git(&["show", ":new.txt"]), "one\ntwo\n");
}

#[test]
fn stale_selection_is_rejected_without_touching_the_index() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1\n2\n3\n", "init");
    f.write("a.txt", "1\nX\n3\n");
    let repo = open(&f);
    let h = hunk_of(&repo, "a.txt", 3);
    f.write("a.txt", "1\nX\n3\nmore\nlines\n"); // header changes
    let err = repo.apply_selection("a.txt", &pick(&h, &[1]), true, 3).unwrap_err();
    assert!(matches!(err, gt_core::AppError::Conflict(_)), "{err:?}");
    assert_eq!(f.git(&["show", ":a.txt"]), "1\n2\n3\n");
}

/// Two editable lines separated by enough unchanged lines that git reports two conflict blocks.
fn conflict_text(first: &str, second: &str) -> String {
    format!("a\n{first}\nc\nd1\nd2\nd3\nd4\nd5\nd6\nd7\ne\n{second}\ng\n")
}

/// main and `other` both edit two separate regions of f.txt differently.
fn conflicted() -> (Fixture, Repo) {
    let f = Fixture::new();
    f.commit_file("f.txt", &conflict_text("b", "f"), "init");
    f.git(&["switch", "-c", "other"]);
    f.commit_file("f.txt", &conflict_text("B-other", "F-other"), "other");
    f.git(&["switch", "main"]);
    f.commit_file("f.txt", &conflict_text("B-main", "F-main"), "main");
    let repo = open(&f);
    let _ = repo.merge("other", "no-ff");
    assert_eq!(repo.status().unwrap().operation.as_deref(), Some("merging"));
    (f, repo)
}

#[test]
fn resolve_conflict_per_block() {
    use gt_core::{ConflictSegment, Resolution};
    let (f, repo) = conflicted();
    let file = repo.conflict_file("f.txt").unwrap();
    let blocks = file
        .segments
        .iter()
        .filter(|s| matches!(s, ConflictSegment::Block { .. }))
        .count();
    assert_eq!(blocks, 2);

    // Wrong number of choices must not touch the file.
    assert!(repo.resolve_conflict("f.txt", &[Resolution::Ours]).is_err());
    assert!(repo.status().unwrap().entries[0].staged == Some(ChangeKind::Conflicted));

    repo.resolve_conflict("f.txt", &[Resolution::Theirs, Resolution::Both])
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(f.path().join("f.txt")).unwrap(),
        conflict_text("B-other", "F-main\nF-other")
    );
    let s = repo.status().unwrap();
    assert!(s.entries.iter().all(|e| e.staged != Some(ChangeKind::Conflicted)));
    repo.commit("merge", "").unwrap();
    assert_eq!(repo.status().unwrap().operation, None);
}

#[test]
fn resolve_whole_file_side() {
    let (f, repo) = conflicted();
    repo.resolve_conflict_side("f.txt", "theirs").unwrap();
    assert_eq!(
        std::fs::read_to_string(f.path().join("f.txt")).unwrap(),
        conflict_text("B-other", "F-other")
    );
    assert!(repo
        .status()
        .unwrap()
        .entries
        .iter()
        .all(|e| e.staged != Some(ChangeKind::Conflicted)));
}

#[test]
fn resolving_a_file_not_in_conflict_is_rejected() {
    let f = Fixture::new();
    f.commit_file("a.txt", "x\n", "init");
    assert!(open(&f).resolve_conflict("a.txt", &[]).is_err());
}

#[test]
fn modify_delete_conflict_keep_or_delete() {
    for keep in [true, false] {
        let f = Fixture::new();
        f.commit_file("g.txt", "one\n", "init");
        f.git(&["switch", "-c", "del"]);
        f.git(&["rm", "g.txt"]);
        f.git(&["commit", "-m", "delete"]);
        f.git(&["switch", "main"]);
        f.commit_file("g.txt", "two\n", "modify");
        let repo = open(&f);
        assert!(repo.merge("del", "no-ff").is_err());
        repo.resolve_deleted("g.txt", keep).unwrap();
        assert_eq!(f.path().join("g.txt").exists(), keep);
        assert!(repo
            .status()
            .unwrap()
            .entries
            .iter()
            .all(|e| e.staged != Some(ChangeKind::Conflicted)));
    }
}

#[test]
fn undo_and_redo_commits() {
    let f = Fixture::new();
    f.commit_file("a.txt", "one\n", "first");
    f.commit_file("a.txt", "two\n", "second");
    f.commit_file("a.txt", "three\n", "third");
    let repo = open(&f);
    assert!(repo.undo_state().unwrap().undo.unwrap().contains("third"));
    assert_eq!(repo.undo_state().unwrap().redo, None);

    repo.undo().unwrap();
    assert_eq!(std::fs::read_to_string(f.path().join("a.txt")).unwrap(), "two\n");
    assert!(repo.undo_state().unwrap().redo.unwrap().contains("third"));
    repo.undo().unwrap();
    assert_eq!(std::fs::read_to_string(f.path().join("a.txt")).unwrap(), "one\n");
    assert!(repo.undo().is_err(), "nothing before the first commit");

    repo.redo().unwrap();
    repo.redo().unwrap();
    assert_eq!(std::fs::read_to_string(f.path().join("a.txt")).unwrap(), "three\n");
    assert_eq!(repo.undo_state().unwrap().redo, None);
    let kinds: Vec<String> = repo.reflog(10).unwrap().into_iter().map(|e| e.kind).collect();
    assert_eq!(
        &kinds[..4],
        ["redo", "redo", "undo", "undo"],
        "markers survive in the reflog"
    );

    // A fresh action invalidates redo.
    repo.undo().unwrap();
    f.commit_file("b.txt", "x\n", "branch off");
    assert_eq!(repo.undo_state().unwrap().redo, None);
}

#[test]
fn undo_keeps_uncommitted_work_and_refuses_when_it_would_clobber_it() {
    let f = Fixture::new();
    f.commit_file("a.txt", "one\n", "first");
    f.commit_file("b.txt", "b\n", "second");
    let repo = open(&f);
    f.write("untouched.txt", "mine\n");
    repo.undo().unwrap();
    assert_eq!(
        std::fs::read_to_string(f.path().join("untouched.txt")).unwrap(),
        "mine\n"
    );

    repo.redo().unwrap();
    f.write("b.txt", "edited\n"); // the undo would have to delete/modify this file
    assert!(repo.undo().is_err());
    assert_eq!(std::fs::read_to_string(f.path().join("b.txt")).unwrap(), "edited\n");
}

#[test]
fn undo_and_redo_a_branch_switch() {
    let f = Fixture::new();
    f.commit_file("a.txt", "one\n", "first");
    let repo = open(&f);
    repo.create_branch("feat", None, true).unwrap();
    f.commit_file("b.txt", "b\n", "on feat");
    repo.checkout("main", false).unwrap();
    assert!(repo.undo_state().unwrap().undo.unwrap().contains("checkout"));

    repo.undo().unwrap();
    assert_eq!(repo.status().unwrap().branch.head.as_deref(), Some("feat"));
    assert!(repo.undo_state().unwrap().redo.unwrap().contains("checkout"));
    repo.redo().unwrap();
    assert_eq!(repo.status().unwrap().branch.head.as_deref(), Some("main"));
}

#[test]
fn undo_is_blocked_mid_merge() {
    let f = Fixture::new();
    f.commit_file("a.txt", "base\n", "init");
    f.git(&["switch", "-c", "x"]);
    f.commit_file("a.txt", "x\n", "x");
    f.git(&["switch", "main"]);
    f.commit_file("a.txt", "main\n", "m");
    let repo = open(&f);
    assert!(repo.merge("x", "no-ff").is_err());
    assert!(repo.undo().is_err());
    repo.merge_abort().unwrap();
    repo.undo().unwrap();
}

#[test]
fn nuke_cleans_everything_but_keeps_a_recoverable_stash() {
    let f = Fixture::new();
    f.commit_file("a.txt", "one\n", "init");
    f.write(".gitignore", "ignored.log\n").write("ignored.log", "keep me\n");
    f.git(&["add", ".gitignore"]);
    f.git(&["commit", "-m", "ignore"]);
    f.write("a.txt", "edited\n")
        .write("new.txt", "untracked\n")
        .write("dir/n2.txt", "x\n");
    f.write("staged.txt", "s\n");
    f.git(&["add", "staged.txt"]);
    let repo = open(&f);

    repo.nuke_working_tree().unwrap();
    assert!(repo.status().unwrap().entries.is_empty(), "tree is clean");
    assert_eq!(std::fs::read_to_string(f.path().join("a.txt")).unwrap(), "one\n");
    assert!(!f.path().join("new.txt").exists() && !f.path().join("staged.txt").exists());
    assert!(f.path().join("ignored.log").exists(), "ignored files are left alone");

    let stashes = repo.stashes().unwrap();
    assert_eq!(stashes.len(), 1);
    assert!(stashes[0].message.contains("lazier-git nuke backup"));

    // Recoverable: popping the backup brings every change and untracked file back.
    repo.stash_pop(0).unwrap();
    assert_eq!(std::fs::read_to_string(f.path().join("a.txt")).unwrap(), "edited\n");
    assert!(f.path().join("new.txt").exists() && f.path().join("dir/n2.txt").exists());
}

#[test]
fn nuke_on_a_clean_tree_does_nothing_and_is_refused_mid_merge() {
    let f = Fixture::new();
    f.commit_file("a.txt", "base\n", "init");
    let repo = open(&f);
    repo.nuke_working_tree().unwrap();
    assert!(repo.stashes().unwrap().is_empty(), "no empty backup stash");

    f.git(&["switch", "-c", "x"]);
    f.commit_file("a.txt", "x\n", "x");
    f.git(&["switch", "main"]);
    f.commit_file("a.txt", "main\n", "m");
    assert!(repo.merge("x", "no-ff").is_err());
    let err = repo.nuke_working_tree().unwrap_err();
    assert!(matches!(err, gt_core::AppError::InvalidArgument(_)), "{err:?}");
    assert_eq!(
        repo.status().unwrap().operation.as_deref(),
        Some("merging"),
        "conflict state untouched"
    );
}

#[test]
fn nuke_without_any_commit_is_rejected_cleanly() {
    let f = Fixture::new();
    f.write("a.txt", "x\n");
    assert!(open(&f).nuke_working_tree().is_err());
    assert!(f.path().join("a.txt").exists(), "nothing was deleted");
}

#[test]
fn log_can_be_limited_to_a_path() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1\n", "touch a");
    f.commit_file("dir/b.txt", "1\n", "touch b");
    f.commit_file("a.txt", "2\n", "touch a again");
    let repo = open(&f);
    let subjects = |p: Option<&str>| -> Vec<String> {
        repo.log_page_filtered(0, 10, None, p, None)
            .unwrap()
            .into_iter()
            .map(|c| c.subject)
            .collect()
    };
    assert_eq!(subjects(Some("a.txt")), ["touch a again", "touch a"]);
    assert_eq!(subjects(Some("dir")), ["touch b"]);
    assert_eq!(subjects(None).len(), 3);
    assert!(repo.log_page_filtered(0, 10, None, Some("--all"), None).is_err());
}

#[test]
fn log_can_be_limited_to_a_branch_without_checking_it_out() {
    let f = Fixture::new();
    f.commit_file(
        "a.txt", "1
", "on main",
    );
    f.git(&["checkout", "-b", "topic"]);
    f.commit_file(
        "b.txt", "1
", "on topic",
    );
    f.git(&["checkout", "-"]);
    f.commit_file(
        "c.txt",
        "1
",
        "main again",
    );
    let repo = open(&f);
    let subjects = |r: Option<&str>| -> Vec<String> {
        repo.log_page_filtered(0, 10, None, None, r)
            .unwrap()
            .into_iter()
            .map(|c| c.subject)
            .collect()
    };
    assert_eq!(subjects(Some("topic")), ["on topic", "on main"]);
    assert_eq!(subjects(None).len(), 3);
    assert!(repo.log_page_filtered(0, 10, None, None, Some("--all")).is_err());
    assert_eq!(
        repo.status().unwrap().branch.head.as_deref(),
        Some("main"),
        "still on main"
    );
}

#[test]
fn history_hides_backup_refs_and_stash_commits_but_keeps_branches_and_detached_head() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1\n", "first");
    f.git(&["switch", "-c", "side"]);
    f.commit_file("b.txt", "x\n", "on side");
    f.git(&["switch", "main"]);
    f.commit_file("a.txt", "2\n", "second");
    let repo = open(&f);
    // A hard reset leaves "second" reachable only through a backup ref; a stash adds WIP commits.
    repo.reset("HEAD~1", "hard").unwrap();
    f.write("a.txt", "wip\n");
    repo.stash_push("wip", false).unwrap();
    assert!(
        f.git(&["rev-list", "--count", "--all"]).trim().parse::<u32>().unwrap() > 3,
        "setup: stray commits exist"
    );

    let subjects: Vec<String> = repo
        .log_page(0, 50, None)
        .unwrap()
        .into_iter()
        .map(|c| c.subject)
        .collect();
    assert_eq!(subjects.len(), 2, "{subjects:?}"); // "first" and the commit on side
    assert!(subjects.contains(&"on side".to_string()) && subjects.contains(&"first".to_string()));
    assert!(
        !subjects.contains(&"second".to_string()),
        "backup-ref commit leaked into history"
    );
    assert!(
        !subjects.iter().any(|s| s.contains("WIP") || s.contains("index on")),
        "stash commits leaked: {subjects:?}"
    );

    // A commit made on a detached HEAD is on no branch but must still be shown.
    f.git(&["checkout", "--detach"]);
    f.commit_file("c.txt", "d\n", "detached work");
    let subjects: Vec<String> = repo
        .log_page(0, 50, None)
        .unwrap()
        .into_iter()
        .map(|c| c.subject)
        .collect();
    assert!(subjects.contains(&"detached work".to_string()), "{subjects:?}");
}

#[test]
fn orphan_branches_are_those_no_remote_has() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "init");
    let bare = Fixture::new();
    bare.git(&["config", "core.bare", "true"]);
    f.git(&["remote", "add", "origin", &bare.path().display().to_string()]);
    let repo = open(&f);
    f.git(&["push", "-u", "origin", "main"]);

    // Pushed (with and without tracking), deleted on the remote, never pushed, and checked out elsewhere.
    f.git(&["branch", "pushed"]);
    f.git(&["push", "origin", "pushed"]);
    f.git(&["branch", "merged-gone"]);
    f.git(&["push", "-u", "origin", "merged-gone"]);
    f.git(&["push", "origin", "--delete", "merged-gone"]);
    f.git(&["switch", "-c", "feature/local"]);
    f.commit_file("b.txt", "2", "local work");
    f.git(&["switch", "main"]);
    let wt = f.path().with_extension("wt");
    f.git(&["worktree", "add", "-b", "elsewhere", &wt.display().to_string()]);

    let mut found = repo.orphan_branches().unwrap();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    let summary: Vec<_> = found.iter().map(|b| (b.name.as_str(), b.gone, b.unpushed)).collect();
    assert_eq!(summary, [("feature/local", false, 1), ("merged-gone", true, 0)]);

    repo.delete_branches(&["feature/local".into(), "merged-gone".into()])
        .unwrap();
    assert!(repo.orphan_branches().unwrap().is_empty());
    assert!(repo.delete_branches(&["--all".into()]).is_err());
    let _ = std::fs::remove_dir_all(&wt);
}

#[test]
fn orphan_branches_need_a_remote() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1", "init");
    f.git(&["branch", "other"]);
    assert!(open(&f).orphan_branches().unwrap().is_empty());
}
