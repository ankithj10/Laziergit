//! Bisect sessions against real git.

use gt_core::AppError;
use gt_git::runner::CommandLog;
use gt_git::{Git, Repo};
use gt_testkit::Fixture;

fn open(f: &Fixture) -> Repo {
    let git = Git::new(None, CommandLog::default()).expect("git available");
    Repo::open(git, f.path()).expect("open repo")
}

/// Ten commits; the file turns "broken" at commit 6.
fn history() -> Fixture {
    let f = Fixture::new();
    for i in 1..=10 {
        let body = format!("{} {i}\n", if i >= 6 { "broken" } else { "fine" });
        f.commit_file("state.txt", &body, &format!("commit {i}"));
    }
    f
}

#[test]
fn bisect_finds_the_first_bad_commit_and_resets() {
    let f = history();
    let repo = open(&f);
    assert!(!repo.bisect_state().unwrap().active);
    let before = f.git(&["rev-parse", "HEAD"]);

    repo.bisect_start("HEAD", "HEAD~9").unwrap();
    assert_eq!(repo.status().unwrap().operation.as_deref(), Some("bisecting"));
    let s = repo.bisect_state().unwrap();
    assert!(s.active && s.culprit.is_none());
    assert_eq!(s.remaining, Some(9), "everything after the good end up to the bad one");
    assert_eq!(s.steps, Some(4));
    assert_eq!(s.marks.len(), 2);

    let mut guard = 0;
    let culprit = loop {
        let s = repo.bisect_state().unwrap();
        if let Some(c) = s.culprit {
            break c;
        }
        let broken = std::fs::read_to_string(f.path().join("state.txt"))
            .unwrap()
            .contains("broken");
        repo.bisect_mark(if broken { "bad" } else { "good" }, None).unwrap();
        guard += 1;
        assert!(guard < 8, "bisect should converge in a few steps");
    };
    assert_eq!(culprit.subject, "commit 6");
    assert!(guard <= 4);

    repo.bisect_reset().unwrap();
    assert_eq!(repo.status().unwrap().operation, None);
    assert_eq!(f.git(&["rev-parse", "HEAD"]), before, "back on the original tip");
    assert!(!repo.bisect_state().unwrap().active);
}

#[test]
fn skip_and_errors() {
    let f = history();
    let repo = open(&f);
    assert!(repo.bisect_mark("good", None).is_err(), "no session yet");
    assert!(repo.bisect_start("--bad", "HEAD").is_err());
    repo.bisect_start("HEAD", "HEAD~9").unwrap();
    assert!(matches!(
        repo.bisect_mark("maybe", None).unwrap_err(),
        AppError::InvalidArgument(_)
    ));
    repo.bisect_mark("skip", None).unwrap();
    assert!(repo.bisect_state().unwrap().marks.iter().any(|m| m.verdict == "skip"));
    assert!(repo.bisect_start("HEAD", "HEAD~1").is_err(), "already bisecting");
    repo.bisect_reset().unwrap();
}

#[test]
fn history_excludes_bisect_refs() {
    let f = history();
    let repo = open(&f);
    repo.bisect_start("HEAD", "HEAD~9").unwrap();
    let log = repo.log_page(0, 50, None).unwrap();
    assert!(
        log.iter().all(|c| c.refs.iter().all(|r| !r.contains("bisect"))),
        "{log:?}"
    );
    repo.bisect_reset().unwrap();
}
