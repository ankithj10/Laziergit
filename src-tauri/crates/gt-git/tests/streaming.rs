//! Cancellable/streaming commands and the askpass bridge, against the real git and helper binary.

use gt_core::AppError;
use gt_git::askpass::{self, Server};
use gt_git::runner::CommandLog;
use gt_git::{Askpass, Git, OpControl};
use gt_testkit::Fixture;
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const HELPER: &str = env!("CARGO_BIN_EXE_lazier-git-askpass");

fn git() -> Git {
    Git::new(None, CommandLog::default()).expect("git available")
}

#[test]
fn progress_lines_are_streamed_and_split_on_carriage_returns() {
    let f = Fixture::new();
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = lines.clone();
    let ctl = OpControl::new(Arc::new(AtomicBool::new(false)), move |l| {
        sink.lock().unwrap().push(l.to_string())
    });
    git()
        .write_streaming(f.path(), ["-c", r"alias.p=!printf 'one\rtwo\nthree' >&2", "p"], &ctl)
        .unwrap();
    assert_eq!(*lines.lock().unwrap(), ["one", "two", "three"]);
}

#[test]
fn cancel_kills_a_running_command_promptly() {
    let f = Fixture::new();
    let flag = Arc::new(AtomicBool::new(false));
    let ctl = OpControl::new(flag, |_| {});
    let canceller = ctl.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        canceller.cancel();
    });
    let started = Instant::now();
    let err = git()
        .write_streaming(f.path(), ["-c", "alias.slow=!sleep 30", "slow"], &ctl)
        .unwrap_err();
    assert!(matches!(err, AppError::Cancelled), "{err:?}");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "took {:?}",
        started.elapsed()
    );
}

#[test]
fn failing_streamed_command_is_classified_from_stderr() {
    let f = Fixture::new();
    let err = git()
        .write_streaming(f.path(), ["checkout", "no-such-branch"], &OpControl::default())
        .unwrap_err();
    assert!(!matches!(err, AppError::Cancelled), "{err:?}");
}

fn run_helper(addr: &str, token: &str, prompt: &str) -> (i32, String) {
    let out = Command::new(HELPER)
        .arg(prompt)
        .env(askpass::ENV_ADDR, addr)
        .env(askpass::ENV_TOKEN, token)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

#[test]
fn helper_round_trips_answer_and_prompt() {
    let seen = Arc::new(Mutex::new(String::new()));
    let sink = seen.clone();
    let server = Server::start(move |p| {
        *sink.lock().unwrap() = p.to_string();
        Some("s3cret".into())
    })
    .unwrap();
    let (code, out) = run_helper(&server.addr, &server.token, "Password for 'https://x@host': ");
    assert_eq!((code, out.as_str()), (0, "s3cret\n"));
    assert_eq!(*seen.lock().unwrap(), "Password for 'https://x@host':");
}

#[test]
fn helper_fails_on_cancel_and_on_wrong_token() {
    let server = Server::start(|_| None).unwrap();
    assert_eq!(
        run_helper(&server.addr, &server.token, "Password:").0,
        1,
        "user cancelled"
    );

    let answering = Server::start(|_| Some("x".into())).unwrap();
    let (code, out) = run_helper(&answering.addr, "not-the-token", "Password:");
    assert_eq!(code, 1);
    assert!(out.is_empty(), "wrong token must never yield an answer");
}

#[test]
fn git_children_get_askpass_env() {
    let f = Fixture::new();
    let server = Server::start(|_| Some("from-app".into())).unwrap();
    let mut g = git();
    g.set_askpass(Askpass {
        helper: HELPER.into(),
        addr: server.addr.clone(),
        token: server.token.clone(),
    });
    // The alias runs through a shell exactly like git runs a real askpass program.
    let out = g
        .write_streaming(
            f.path(),
            ["-c", "alias.ask=!$GIT_ASKPASS \"Password:\"", "ask"],
            &OpControl::default(),
        )
        .unwrap();
    assert_eq!(out.stdout_str().trim(), "from-app");
    // Secrets never reach the command log.
    let log = g.log().snapshot();
    assert!(log
        .iter()
        .all(|r| !r.argv.join(" ").contains(&server.token) && !r.stderr.contains("from-app")));
}
