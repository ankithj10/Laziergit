//! Free-form command lines typed into the command log, run through Git's own bash. This is the one place
//! a shell is used; everything else drives git through argv vectors.

use crate::runner::{redact, OpControl, Output};
use crate::Git;
use gt_core::{AppError, AppResult, CommandRecord};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// A typed command that is still running after this long is killed.
pub const SHELL_TIMEOUT: Duration = Duration::from_secs(120);
/// Output beyond this is dropped, so `cat` on a huge file cannot flood the webview.
const OUTPUT_LIMIT: usize = 256 * 1024;

/// The bash that ships with Git for Windows (`<root>\bin\bash.exe`, found from git's own location),
/// else `bash` / `sh` on `PATH`.
pub fn find_bash(git_exe: &Path) -> PathBuf {
    if cfg!(windows) {
        for dir in git_exe.ancestors().skip(1).take(4) {
            let c = dir.join("bin").join("bash.exe");
            if c.is_file() {
                return c;
            }
        }
        return PathBuf::from("bash.exe");
    }
    PathBuf::from(if Path::new("/bin/bash").is_file() {
        "/bin/bash"
    } else {
        "/bin/sh"
    })
}

fn read_capped(mut r: impl Read) -> Vec<u8> {
    let (mut buf, mut chunk) = (Vec::new(), [0u8; 8192]);
    while let Ok(n) = r.read(&mut chunk) {
        if n == 0 {
            break;
        }
        // Keep draining after the cap so the child never blocks on a full pipe.
        let room = OUTPUT_LIMIT.saturating_sub(buf.len());
        buf.extend_from_slice(&chunk[..n.min(room)]);
    }
    buf
}

impl Git {
    /// Run `line` with bash in `cwd`. Stdin is closed, so anything that waits for input fails instead of
    /// hanging. Stops on `ctl` cancellation or after `timeout`.
    pub fn run_shell(&self, cwd: &Path, line: &str, timeout: Duration, ctl: &OpControl) -> AppResult<Output> {
        let started = Instant::now();
        let record = |code: Option<i32>, stderr: &str| {
            self.log().push(CommandRecord {
                argv: vec![redact(line)],
                cwd: cwd.display().to_string(),
                duration_ms: started.elapsed().as_millis().min(u32::MAX as u128) as u32,
                exit_code: code,
                stderr: redact(stderr),
            });
        };
        let mut cmd = Command::new(find_bash(self.exe()));
        cmd.current_dir(cwd)
            .args(["-c", line])
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        crate::runner::own_process_group(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| {
            record(None, &e.to_string());
            if e.kind() == std::io::ErrorKind::NotFound {
                AppError::Unknown("bash was not found; install Git for Windows or put bash on PATH".into())
            } else {
                AppError::Unknown(e.to_string())
            }
        })?;
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let out_thread = std::thread::spawn(move || read_capped(stdout));
        let err_thread = std::thread::spawn(move || read_capped(stderr));

        let status = loop {
            let stop = if ctl.is_cancelled() {
                Some(("cancelled", AppError::Cancelled))
            } else if started.elapsed() >= timeout {
                Some((
                    "timed out",
                    AppError::Unknown(format!("command timed out after {}s", timeout.as_secs())),
                ))
            } else {
                None
            };
            if let Some((why, err)) = stop {
                crate::runner::kill_tree(&mut child);
                let _ = child.wait();
                // The reader threads are left to finish alone. On Windows a process started by bash can
                // outlive the tree kill and hold the pipes open, and the output is discarded anyway.
                record(None, why);
                return Err(err);
            }
            match child.try_wait() {
                Ok(Some(st)) => break st,
                Ok(None) => std::thread::sleep(Duration::from_millis(25)),
                Err(e) => {
                    record(None, &e.to_string());
                    return Err(AppError::Unknown(e.to_string()));
                }
            }
        };
        let stdout = out_thread.join().unwrap_or_default();
        let stderr = String::from_utf8_lossy(&err_thread.join().unwrap_or_default()).into_owned();
        let code = status.code().unwrap_or(-1);
        record(Some(code), &stderr);
        Ok(Output { stdout, stderr, code })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::CommandLog;

    fn git() -> Option<Git> {
        Git::new(None, CommandLog::default()).ok()
    }

    #[test]
    fn runs_a_pipeline_in_the_given_folder() {
        let Some(git) = git() else { return };
        let dir = std::env::temp_dir();
        let out = git
            .run_shell(
                &dir,
                "echo hello | tr a-z A-Z && exit 3",
                Duration::from_secs(20),
                &OpControl::default(),
            )
            .unwrap();
        assert_eq!(out.stdout_str().trim(), "HELLO");
        assert_eq!(out.code, 3);
        assert_eq!(git.log().snapshot().last().unwrap().exit_code, Some(3));
    }

    #[test]
    fn times_out_and_does_not_wait_on_stdin() {
        let Some(git) = git() else { return };
        let dir = std::env::temp_dir();
        let t = Instant::now();
        assert!(git
            .run_shell(&dir, "sleep 30", Duration::from_millis(300), &OpControl::default())
            .is_err());
        assert!(t.elapsed() < Duration::from_secs(10));
        // Here `sleep` is a child of bash, so killing bash alone would leave it holding the pipes.
        let t = Instant::now();
        assert!(git
            .run_shell(
                &dir,
                "sleep 30; true",
                Duration::from_millis(300),
                &OpControl::default()
            )
            .is_err());
        assert!(t.elapsed() < Duration::from_secs(10));
        // `cat` sees closed stdin and returns at once.
        let out = git
            .run_shell(&dir, "cat", Duration::from_secs(20), &OpControl::default())
            .unwrap();
        assert_eq!(out.code, 0);
    }
}
