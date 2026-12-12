//! Performance budgets from the plan (section 8.9), checked against generated repositories.
//! Budgets are the plan's numbers; a failure means a real regression, not CI noise, because each
//! operation is a single git invocation.

use gt_git::runner::CommandLog;
use gt_git::{Git, Repo};
use gt_testkit::Fixture;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn open(f: &Fixture) -> Repo {
    Repo::open(Git::new(None, CommandLog::default()).unwrap(), f.path()).unwrap()
}

fn fast_import(f: &Fixture, stream: String) {
    let mut child = Command::new("git")
        .current_dir(f.path())
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .expect("spawn fast-import");
    child.stdin.take().unwrap().write_all(stream.as_bytes()).unwrap();
    assert!(child.wait().unwrap().success());
}

/// Best of three, so one scheduling hiccup does not fail the build.
fn best_of_three(mut op: impl FnMut()) -> Duration {
    (0..3)
        .map(|_| {
            let t = Instant::now();
            op();
            t.elapsed()
        })
        .min()
        .unwrap()
}

#[test]
fn first_500_log_rows_on_10k_commits_under_200ms() {
    let f = Fixture::new();
    let mut s = String::new();
    for i in 0..10_000 {
        let msg = format!("commit number {i}");
        s.push_str(&format!(
            "commit refs/heads/main\ncommitter T <t@example.com> {} +0000\ndata {}\n{}\nM 644 inline f.txt\ndata 2\n{}\n\n",
            1_700_000_000 + i,
            msg.len(),
            msg,
            i % 10
        ));
    }
    fast_import(&f, s);
    let repo = open(&f);
    let elapsed = best_of_three(|| assert_eq!(repo.log_page(0, 500, None).unwrap().len(), 500));
    assert!(elapsed < Duration::from_millis(200), "log page took {elapsed:?}");
}

#[test]
fn status_with_5k_changed_files_under_150ms() {
    let f = Fixture::new();
    let mut s = String::from("commit refs/heads/main\ncommitter T <t@example.com> 1700000000 +0000\ndata 4\nbulk\n");
    for i in 0..5_000 {
        s.push_str(&format!("M 644 inline dir{}/file{i}.txt\ndata 2\na\n\n", i % 50));
    }
    fast_import(&f, s);
    f.git(&["reset", "--hard"]);
    for i in 0..5_000 {
        std::fs::write(f.path().join(format!("dir{}/file{i}.txt", i % 50)), "changed content\n").unwrap();
    }
    let repo = open(&f);
    repo.status().unwrap(); // refresh the index stat cache once, like a long-running app would have
    let elapsed = best_of_three(|| assert_eq!(repo.status().unwrap().entries.len(), 5_000));
    assert!(elapsed < Duration::from_millis(150), "status took {elapsed:?}");
}
