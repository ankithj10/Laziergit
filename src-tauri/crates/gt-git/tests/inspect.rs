//! Blame, compare and difftool against real git.

use gt_core::{AppError, DiffSpec};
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

#[test]
fn blame_attributes_lines_and_marks_uncommitted_ones() {
    let f = Fixture::new();
    f.commit_file("f.txt", "one\ntwo\n", "first");
    f.commit_file("f.txt", "one\ntwo\nthree\n", "second");
    let repo = open(&f);
    let first = oid(&f, "HEAD~1");
    let second = oid(&f, "HEAD");

    let b = repo.blame("f.txt", None).unwrap();
    assert_eq!(
        b.iter().map(|l| l.content.as_str()).collect::<Vec<_>>(),
        ["one", "two", "three"]
    );
    assert_eq!(b[0].oid, first);
    assert_eq!(b[2].oid, second);
    assert_eq!((b[0].author.as_str(), b[0].summary.as_str()), ("Test User", "first"));
    assert_eq!(b[2].line, 3);

    // As of an older revision there are only two lines.
    assert_eq!(repo.blame("f.txt", Some(&first)).unwrap().len(), 2);

    f.write("f.txt", "one\ntwo\nthree\nfour\n");
    let b = repo.blame("f.txt", None).unwrap();
    assert_eq!(b[3].oid, "0".repeat(40));
    assert!(repo.blame("nope.txt", None).is_err());
    assert!(repo.blame("--output=x", None).is_err());
}

#[test]
fn compare_lists_unique_commits_and_differing_files() {
    let f = Fixture::new();
    f.commit_file("base.txt", "base\n", "base");
    f.git(&["switch", "-c", "feat"]);
    f.commit_file("a.txt", "a\n", "feat a");
    f.commit_file("base.txt", "changed\n", "feat base");
    f.git(&["switch", "main"]);
    f.commit_file("m.txt", "m\n", "main m");
    let repo = open(&f);

    let c = repo.compare("main", "feat").unwrap();
    assert_eq!(
        c.only_from.iter().map(|x| x.subject.as_str()).collect::<Vec<_>>(),
        ["main m"]
    );
    assert_eq!(
        c.only_to.iter().map(|x| x.subject.as_str()).collect::<Vec<_>>(),
        ["feat base", "feat a"]
    );
    let mut files: Vec<_> = c.files.iter().map(|x| format!("{}{}", x.status, x.path)).collect();
    files.sort();
    assert_eq!(files, ["Aa.txt", "Dm.txt", "Mbase.txt"]);
    assert!(repo.compare("main", "nonexistent").is_err());

    let d = repo
        .diff(&DiffSpec::Compare {
            from: "main".into(),
            to: "feat".into(),
            path: "base.txt".into(),
        })
        .unwrap();
    assert!(!d.hunks.is_empty());
}

#[test]
fn difftool_needs_a_configured_tool() {
    let f = Fixture::new();
    f.commit_file("f.txt", "1\n", "one");
    f.write("f.txt", "2\n");
    let repo = open(&f);
    let spec = DiffSpec::Unstaged { path: "f.txt".into() };
    // A machine-level diff.tool would defeat this check, so only assert the error when none is set.
    let global = std::process::Command::new("git")
        .args(["config", "--global", "--get", "diff.tool"])
        .output()
        .unwrap();
    if global.stdout.is_empty() {
        assert!(matches!(
            repo.difftool(&spec).unwrap_err(),
            AppError::InvalidArgument(_)
        ));
    }
    f.git(&["config", "diff.tool", "noop"]);
    f.git(&["config", "difftool.noop.cmd", "exit 0"]);
    repo.difftool(&spec).unwrap();
    repo.difftool(&DiffSpec::Commit {
        oid: oid(&f, "HEAD"),
        path: "f.txt".into(),
    })
    .unwrap();
    assert!(repo.difftool(&DiffSpec::Unstaged { path: "-x".into() }).is_err());
}
