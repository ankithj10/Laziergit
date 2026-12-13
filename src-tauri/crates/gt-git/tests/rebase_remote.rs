//! Rebase (clean, conflicting, continue/skip/abort) and remote management against real git.

use gt_core::{AppError, ChangeKind};
use gt_git::runner::CommandLog;
use gt_git::{Git, OpControl, Repo};
use gt_testkit::Fixture;

fn open(f: &Fixture) -> Repo {
    let git = Git::new(None, CommandLog::default()).expect("git available");
    Repo::open(git, f.path()).expect("open repo")
}

fn read(f: &Fixture, rel: &str) -> String {
    std::fs::read_to_string(f.path().join(rel)).unwrap()
}

fn bare(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("lazier-git-rr-{tag}-{}.git", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::process::Command::new("git")
        .args(["init", "--bare", "-b", "main"])
        .arg(&p)
        .output()
        .unwrap();
    p
}

/// main has "m1"; feat branches off the base and adds two commits touching `file`.
fn diverged(conflict: bool) -> (Fixture, Repo) {
    let f = Fixture::new();
    f.commit_file("file.txt", "base\n", "base");
    f.git(&["switch", "-c", "feat"]);
    f.commit_file(if conflict { "file.txt" } else { "f1.txt" }, "feat1\n", "feat one");
    f.commit_file("f2.txt", "feat2\n", "feat two");
    f.git(&["switch", "main"]);
    f.commit_file(if conflict { "file.txt" } else { "m1.txt" }, "main1\n", "main one");
    f.git(&["switch", "feat"]);
    let repo = open(&f);
    (f, repo)
}

#[test]
fn clean_rebase_replays_commits_and_keeps_a_backup() {
    let (f, repo) = diverged(false);
    repo.rebase("main").unwrap();
    assert_eq!(repo.status().unwrap().operation, None);
    let log = f.git(&["log", "--format=%s", "-n3"]);
    assert_eq!(log.lines().collect::<Vec<_>>(), ["feat two", "feat one", "main one"]);
    let backups = f.git(&["for-each-ref", "refs/lazier-git/backup/"]);
    assert_eq!(backups.lines().count(), 1, "pre-rebase tip is kept");
}

#[test]
fn conflicting_rebase_pauses_then_continues() {
    let (f, repo) = diverged(true);
    let err = repo.rebase("main").unwrap_err();
    assert!(matches!(err, AppError::Conflict(_)), "{err:?}");
    let s = repo.status().unwrap();
    assert_eq!(s.operation.as_deref(), Some("rebasing"));
    assert_eq!(s.step.as_deref(), Some("1/2"));
    assert!(s.entries.iter().any(|e| e.staged == Some(ChangeKind::Conflicted)));
    assert!(repo.rebase("main").is_err(), "cannot start a second rebase");

    // Resolve by taking the replayed commit's side and continue; the second commit then applies cleanly.
    repo.resolve_conflict_side("file.txt", "theirs").unwrap();
    repo.rebase_continue().unwrap();
    let s = repo.status().unwrap();
    assert_eq!(s.operation, None);
    assert_eq!(read(&f, "file.txt"), "feat1\n");
    assert_eq!(
        f.git(&["log", "--format=%s", "-n3"]).lines().collect::<Vec<_>>(),
        ["feat two", "feat one", "main one"]
    );
}

#[test]
fn continue_without_resolving_stays_paused() {
    let (_f, repo) = diverged(true);
    let _ = repo.rebase("main");
    let err = repo.rebase_continue().unwrap_err();
    assert!(matches!(err, AppError::Conflict(_)), "{err:?}");
    assert_eq!(repo.status().unwrap().operation.as_deref(), Some("rebasing"));
}

#[test]
fn skip_drops_the_conflicting_commit() {
    let (f, repo) = diverged(true);
    let _ = repo.rebase("main");
    repo.rebase_skip().unwrap();
    assert_eq!(repo.status().unwrap().operation, None);
    assert_eq!(
        f.git(&["log", "--format=%s", "-n2"]).lines().collect::<Vec<_>>(),
        ["feat two", "main one"]
    );
    assert_eq!(read(&f, "file.txt"), "main1\n");
}

#[test]
fn abort_restores_the_original_branch() {
    let (f, repo) = diverged(true);
    let before = f.git(&["rev-parse", "HEAD"]);
    let _ = repo.rebase("main");
    repo.rebase_abort().unwrap();
    let s = repo.status().unwrap();
    assert_eq!(s.operation, None);
    assert_eq!(s.branch.head.as_deref(), Some("feat"));
    assert_eq!(f.git(&["rev-parse", "HEAD"]), before);
}

#[test]
fn rebase_rejects_option_like_input() {
    let (_f, repo) = diverged(false);
    assert!(repo.rebase("--exec=evil").is_err());
}

#[test]
fn manage_remotes() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1\n", "init");
    let repo = open(&f);
    assert!(repo.remotes().unwrap().is_empty());

    repo.add_remote("origin", "https://user:secret@example.com/x/y.git")
        .unwrap();
    let r = repo.remotes().unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(
        r[0].fetch_url, "https://***@example.com/x/y.git",
        "credentials never reach the UI"
    );

    repo.rename_remote("origin", "up").unwrap();
    repo.set_remote_url("up", "https://example.com/z.git").unwrap();
    assert_eq!(repo.remotes().unwrap()[0].name, "up");
    assert_eq!(repo.remotes().unwrap()[0].push_url, "https://example.com/z.git");
    repo.remove_remote("up").unwrap();
    assert!(repo.remotes().unwrap().is_empty());

    assert!(repo.add_remote("evil", "ext::sh -c touch pwned").is_err());
    assert!(repo.add_remote("-x", "https://a/b").is_err());
}

#[test]
fn remote_tags_push_list_delete_fetch() {
    let f = Fixture::new();
    f.commit_file("a.txt", "1\n", "init");
    let remote = bare("tags");
    let repo = open(&f);
    repo.add_remote("origin", remote.to_str().unwrap()).unwrap();
    repo.push(false).unwrap();
    repo.create_tag("v1", None, "").unwrap();
    repo.create_tag("v2", None, "annotated").unwrap();
    let ctl = OpControl::default();

    assert!(repo.remote_tags("origin", &ctl).unwrap().is_empty());
    repo.push_tag("origin", "v1", &ctl).unwrap();
    repo.push_tag("origin", "v2", &ctl).unwrap();
    let mut names: Vec<_> = repo
        .remote_tags("origin", &ctl)
        .unwrap()
        .into_iter()
        .map(|t| t.name)
        .collect();
    names.sort();
    assert_eq!(names, ["v1", "v2"]);

    repo.delete_remote_tag("origin", "v1", &ctl).unwrap();
    let names: Vec<_> = repo
        .remote_tags("origin", &ctl)
        .unwrap()
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert_eq!(names, ["v2"]);

    // A second clone sees the remaining tag after fetching just that remote.
    repo.delete_tag("v2").unwrap();
    repo.fetch_remote_with("origin", &ctl).unwrap();
    assert!(repo.tags().unwrap().iter().any(|t| t.name == "v2"));

    assert!(repo.push_tag("origin", "a:b", &ctl).is_err());
    assert!(repo.push_tag("--mirror", "v1", &ctl).is_err());
    let _ = std::fs::remove_dir_all(&remote);
}
