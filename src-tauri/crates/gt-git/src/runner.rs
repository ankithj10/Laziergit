use crate::locate::{find_git, parse_version, MIN_VERSION};
use gt_core::{AppError, AppResult, CommandRecord};
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LOG_CAPACITY: usize = 500;
const STDERR_LOG_LIMIT: usize = 2000;

#[derive(Debug)]
pub struct Output {
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub code: i32,
}

impl Output {
    pub fn stdout_str(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

/// Bounded ring buffer of executed commands, shared by all runners.
#[derive(Clone, Default)]
pub struct CommandLog(Arc<Mutex<VecDeque<CommandRecord>>>);

impl CommandLog {
    pub(crate) fn push(&self, rec: CommandRecord) {
        let mut q = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() == LOG_CAPACITY {
            q.pop_front();
        }
        q.push_back(rec);
    }

    /// Log a non-git program (a hosting or AI CLI). Arguments and stderr are redacted and capped like git's.
    pub(crate) fn record_cli(
        &self,
        program: &str,
        args: &[String],
        cwd: &Path,
        started: Instant,
        exit_code: Option<i32>,
        stderr: &str,
    ) {
        self.push(CommandRecord {
            argv: std::iter::once(program.to_string())
                .chain(args.iter().map(|a| redact(a)))
                .collect(),
            cwd: cwd.display().to_string(),
            duration_ms: started.elapsed().as_millis().min(u32::MAX as u128) as u32,
            exit_code,
            stderr: truncate(&redact(stderr), STDERR_LOG_LIMIT),
        });
    }

    pub fn snapshot(&self) -> Vec<CommandRecord> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    }
}

#[derive(Clone)]
pub struct Git {
    exe: PathBuf,
    pub version: (u32, u32, u32),
    log: CommandLog,
    askpass: Option<Askpass>,
}

/// How child git processes reach the app's credential prompt (see `askpass`).
#[derive(Clone, Debug)]
pub struct Askpass {
    pub helper: PathBuf,
    pub addr: String,
    pub token: String,
}

type LineSink = Arc<dyn Fn(&str) + Send + Sync>;

/// Cancellation flag and progress sink for one long-running git command.
#[derive(Clone, Default)]
pub struct OpControl {
    cancelled: Arc<AtomicBool>,
    on_line: Option<LineSink>,
}

impl OpControl {
    pub fn new(cancelled: Arc<AtomicBool>, on_line: impl Fn(&str) + Send + Sync + 'static) -> Self {
        OpControl {
            cancelled,
            on_line: Some(Arc::new(on_line)),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

impl Git {
    pub fn new(override_path: Option<&Path>, log: CommandLog) -> AppResult<Self> {
        let exe = find_git(override_path)?;
        let mut git = Git {
            exe,
            version: (0, 0, 0),
            log,
            askpass: None,
        };
        let out = git.run_raw(Path::new("."), ["--version"], false)?;
        let ver = parse_version(&out.stdout_str())
            .ok_or_else(|| AppError::Unknown("unrecognised git --version output".into()))?;
        if (ver.0, ver.1) < MIN_VERSION {
            return Err(AppError::GitTooOld {
                found: format!("{}.{}.{}", ver.0, ver.1, ver.2),
                required: format!("{}.{}", MIN_VERSION.0, MIN_VERSION.1),
            });
        }
        git.version = ver;
        Ok(git)
    }

    pub fn set_askpass(&mut self, askpass: Askpass) {
        self.askpass = Some(askpass);
    }

    pub fn exe(&self) -> &Path {
        &self.exe
    }

    pub fn log(&self) -> &CommandLog {
        &self.log
    }

    /// Run a read-only background command: no optional locks, so polling never blocks the user.
    pub fn read<I, S>(&self, cwd: &Path, args: I) -> AppResult<Output>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.run_checked(cwd, args, true)
    }

    /// Run a command that may modify the repository.
    pub fn write<I, S>(&self, cwd: &Path, args: I) -> AppResult<Output>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.run_checked(cwd, args, false)
    }

    /// Like [`Git::write`] with extra environment variables (e.g. `GIT_REFLOG_ACTION`).
    pub fn write_env<I, S>(&self, cwd: &Path, args: I, env: &[(&str, &str)]) -> AppResult<Output>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let out = self.run_raw_env(cwd, args, false, env)?;
        if out.code == 0 {
            Ok(out)
        } else {
            Err(AppError::from_stderr(&out.stderr))
        }
    }

    /// Like [`Git::write_env`], but only a failed run is added to the command log.
    pub fn write_env_unlogged<I, S>(&self, cwd: &Path, args: I, env: &[(&str, &str)]) -> AppResult<Output>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let args: Vec<_> = args.into_iter().collect();
        let started = Instant::now();
        let mut cmd = self.command(cwd, &args, false);
        cmd.envs(env.iter().copied());
        let o = cmd.output().map_err(|e| {
            self.record(&args, cwd, started, None, &e.to_string());
            Self::spawn_error(cwd, &e)
        })?;
        let stderr = String::from_utf8_lossy(&o.stderr).into_owned();
        let code = o.status.code().unwrap_or(-1);
        if code != 0 {
            self.record(&args, cwd, started, Some(code), &stderr);
            return Err(AppError::from_stderr(&stderr));
        }
        Ok(Output {
            stdout: o.stdout,
            stderr,
            code,
        })
    }

    fn run_checked<I, S>(&self, cwd: &Path, args: I, background: bool) -> AppResult<Output>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let out = self.run_raw(cwd, args, background)?;
        if out.code == 0 {
            Ok(out)
        } else {
            Err(AppError::from_stderr(&out.stderr))
        }
    }

    fn command(&self, cwd: &Path, args: &[impl AsRef<OsStr>], background: bool) -> Command {
        let mut cmd = Command::new(&self.exe);
        cmd.current_dir(cwd)
            .args(["--no-pager", "-c", "core.quotepath=false"])
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if background {
            cmd.env("GIT_OPTIONAL_LOCKS", "0");
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        cmd
    }

    fn record(&self, args: &[impl AsRef<OsStr>], cwd: &Path, started: Instant, exit_code: Option<i32>, stderr: &str) {
        let argv: Vec<String> = std::iter::once("git".to_string())
            .chain(args.iter().map(|a| redact(&a.as_ref().to_string_lossy())))
            .collect();
        self.log.push(CommandRecord {
            argv,
            cwd: cwd.display().to_string(),
            duration_ms: started.elapsed().as_millis().min(u32::MAX as u128) as u32,
            exit_code,
            stderr: truncate(&redact(stderr), STDERR_LOG_LIMIT),
        });
    }

    fn spawn_error(cwd: &Path, e: &std::io::Error) -> AppError {
        if e.kind() == std::io::ErrorKind::NotFound {
            if cwd.is_dir() {
                AppError::GitNotFound
            } else {
                AppError::NotARepo(cwd.display().to_string())
            }
        } else {
            AppError::Unknown(e.to_string())
        }
    }

    fn run_raw<I, S>(&self, cwd: &Path, args: I, background: bool) -> AppResult<Output>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.run_raw_env(cwd, args, background, &[])
    }

    fn run_raw_env<I, S>(&self, cwd: &Path, args: I, background: bool, env: &[(&str, &str)]) -> AppResult<Output>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let args: Vec<_> = args.into_iter().collect();
        let started = Instant::now();
        let mut cmd = self.command(cwd, &args, background);
        cmd.envs(env.iter().copied());
        match cmd.output() {
            Ok(o) => {
                let stderr = String::from_utf8_lossy(&o.stderr).into_owned();
                let code = o.status.code().unwrap_or(-1);
                self.record(&args, cwd, started, Some(code), &stderr);
                Ok(Output {
                    stdout: o.stdout,
                    stderr,
                    code,
                })
            }
            Err(e) => {
                self.record(&args, cwd, started, None, &e.to_string());
                Err(Self::spawn_error(cwd, &e))
            }
        }
    }

    /// Start a command and leave it running (a GUI difftool): nothing is read back, and the process is
    /// reaped on a background thread. A failure to start is reported; what the tool does afterwards is not.
    pub fn spawn_detached<I, S>(&self, cwd: &Path, args: I) -> AppResult<()>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let args: Vec<_> = args.into_iter().collect();
        let started = Instant::now();
        let mut cmd = self.command(cwd, &args, false);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let mut child = cmd.spawn().map_err(|e| {
            self.record(&args, cwd, started, None, &e.to_string());
            Self::spawn_error(cwd, &e)
        })?;
        self.record(&args, cwd, started, None, "started, left running");
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }

    /// Run a command that may modify the repository, feeding `input` to its stdin (`git apply -`).
    pub fn write_stdin<I, S>(&self, cwd: &Path, args: I, input: &[u8]) -> AppResult<Output>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        use std::io::Write;
        let args: Vec<_> = args.into_iter().collect();
        let started = Instant::now();
        let mut cmd = self.command(cwd, &args, false);
        cmd.stdin(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| {
            self.record(&args, cwd, started, None, &e.to_string());
            Self::spawn_error(cwd, &e)
        })?;
        let mut stdin = child.stdin.take().expect("piped stdin");
        let data = input.to_vec();
        // Write on a thread so a full pipe cannot deadlock against git's own output.
        let writer = std::thread::spawn(move || {
            let _ = stdin.write_all(&data);
        });
        let o = child.wait_with_output().map_err(|e| {
            self.record(&args, cwd, started, None, &e.to_string());
            AppError::Unknown(e.to_string())
        })?;
        let _ = writer.join();
        let stderr = String::from_utf8_lossy(&o.stderr).into_owned();
        let code = o.status.code().unwrap_or(-1);
        self.record(&args, cwd, started, Some(code), &stderr);
        if code == 0 {
            Ok(Output {
                stdout: o.stdout,
                stderr,
                code,
            })
        } else {
            Err(AppError::from_stderr(&stderr))
        }
    }

    /// Run a network command that can be cancelled and reports progress lines (`--progress` output).
    /// Credential prompts are routed to the app through the askpass bridge when it is configured.
    pub fn write_streaming<I, S>(&self, cwd: &Path, args: I, ctl: &OpControl) -> AppResult<Output>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let args: Vec<_> = args.into_iter().collect();
        let mut cmd = self.command(cwd, &args, false);
        if let Some(a) = &self.askpass {
            let helper = askpass_command(&a.helper);
            cmd.env("GIT_ASKPASS", &helper)
                .env("SSH_ASKPASS", &helper)
                .env("SSH_ASKPASS_REQUIRE", "force")
                .env(crate::askpass::ENV_ADDR, &a.addr)
                .env(crate::askpass::ENV_TOKEN, &a.token);
        }
        own_process_group(&mut cmd);
        let started = Instant::now();
        let mut child = cmd.spawn().map_err(|e| {
            self.record(&args, cwd, started, None, &e.to_string());
            Self::spawn_error(cwd, &e)
        })?;

        let mut stdout = child.stdout.take().expect("piped stdout");
        let mut stderr = child.stderr.take().expect("piped stderr");
        let out_thread = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stdout.read_to_end(&mut buf);
            buf
        });
        let on_line = ctl.on_line.clone();
        let err_thread = std::thread::spawn(move || {
            // Progress is rewritten in place with `\r`, so split on both separators.
            let (mut all, mut line, mut chunk) = (Vec::new(), Vec::new(), [0u8; 4096]);
            let emit = |line: &mut Vec<u8>| {
                if !line.is_empty() {
                    if let Some(f) = &on_line {
                        f(String::from_utf8_lossy(line).trim());
                    }
                    line.clear();
                }
            };
            while let Ok(n) = stderr.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                all.extend_from_slice(&chunk[..n]);
                for &b in &chunk[..n] {
                    if b == b'\r' || b == b'\n' {
                        emit(&mut line);
                    } else {
                        line.push(b);
                    }
                }
            }
            emit(&mut line);
            all
        });

        let status = loop {
            if ctl.is_cancelled() {
                kill_tree(&mut child);
                let _ = child.wait();
                let _ = (out_thread.join(), err_thread.join());
                self.record(&args, cwd, started, None, "cancelled");
                return Err(AppError::Cancelled);
            }
            match child.try_wait() {
                Ok(Some(st)) => break st,
                Ok(None) => std::thread::sleep(Duration::from_millis(25)),
                Err(e) => {
                    self.record(&args, cwd, started, None, &e.to_string());
                    return Err(AppError::Unknown(e.to_string()));
                }
            }
        };
        let stdout = out_thread.join().unwrap_or_default();
        let stderr = String::from_utf8_lossy(&err_thread.join().unwrap_or_default()).into_owned();
        let code = status.code().unwrap_or(-1);
        self.record(&args, cwd, started, Some(code), &stderr);
        if code == 0 {
            Ok(Output { stdout, stderr, code })
        } else {
            Err(AppError::from_stderr(&stderr))
        }
    }
}

/// Lets [`kill_tree`] reach a command's descendants on Unix. Windows finds them by parent process.
pub(crate) fn own_process_group(cmd: &mut Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(cmd, 0);
    #[cfg(not(unix))]
    let _ = cmd;
}

/// Terminate git and everything it spawned (ssh, credential helpers, remote-https).
/// The command must have been prepared with [`own_process_group`].
pub(crate) fn kill_tree(child: &mut std::process::Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .creation_flags(0x0800_0000)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    // A negative pid signals the whole group. Survivors would hold the output pipes open.
    #[cfg(unix)]
    // SAFETY: `kill` takes plain integers, and the unreaped child keeps its group id from being reused.
    unsafe {
        libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL);
    }
    let _ = child.kill();
}

/// `GIT_ASKPASS` is run through a shell by git, so quote paths with spaces and use forward slashes.
fn askpass_command(helper: &Path) -> String {
    let p = helper.display().to_string().replace('\\', "/");
    if p.contains(' ') {
        format!("\"{p}\"")
    } else {
        p
    }
}

/// Strip credentials embedded in URLs (`https://user:pass@host`) before logging.
pub(crate) fn redact(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("://") {
        let (head, tail) = rest.split_at(i + 3);
        out.push_str(head);
        let end = tail.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(tail.len());
        match tail[..end].rfind('@') {
            Some(at) => {
                out.push_str("***@");
                out.push_str(&tail[at + 1..end]);
            }
            None => out.push_str(&tail[..end]),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_url_credentials() {
        assert_eq!(
            redact("https://me:secret@github.com/x/y.git"),
            "https://***@github.com/x/y.git"
        );
        assert_eq!(redact("https://github.com/x/y.git"), "https://github.com/x/y.git");
        assert_eq!(redact("fatal: bad"), "fatal: bad");
    }
}
