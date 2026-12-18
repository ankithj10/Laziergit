//! Experimental: draft a commit message by handing the staged diff to an AI provider's CLI.
//!
//! Only the fixed adapters below can be launched, and only from names found on `PATH`; the webview names a
//! provider id, never a command line. The user's own CLI sign-in is used, so the app never sees a key.
//!
//! Everything here is built to spend as few tokens as possible: the diff is compacted and capped, the
//! instructions are a few dozen tokens, the CLI runs in an empty scratch folder (so no project memory files
//! such as CLAUDE.md or AGENTS.md are loaded), tools are switched off where the CLI allows it, and a small,
//! fast model is chosen where the CLI lets us.

use crate::editors::which;
use crate::repo::Repo;
use crate::runner::CommandLog;
use gt_core::{AiProvider, AppError, AppResult, CommitSuggestion};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(120);
/// Characters of diff sent (about 1.5k tokens).
const DIFF_BUDGET: usize = 6000;
/// A file never gets less than this, so a huge file cannot starve the small ones.
const MIN_PER_FILE: usize = 500;
/// Lines longer than this (minified code, data blobs) are cut.
const MAX_LINE: usize = 160;
/// How many recent subjects show the repository's style.
const RECENT: usize = 5;

/// The whole prompt apart from the data. Kept short on purpose: it is paid for on every call.
pub const INSTRUCTIONS: &str =
    "Write a git commit message for the diff. Line 1: imperative summary, max 50 chars, no period. \
Only if needed: blank line, then up to 3 short \"- \" bullets saying why. Match the style of the recent subjects. \
Reply with the message only.";

struct Provider {
    id: &'static str,
    label: &'static str,
    /// Executable names tried in order (Windows launchers are often `.cmd` files; extensionless npm shims are not runnable there).
    exes: &'static [&'static str],
}

const PROVIDERS: &[Provider] = &[
    Provider {
        id: "claude",
        label: "Claude Code",
        exes: &["claude.exe", "claude.cmd", "claude"],
    },
    Provider {
        id: "codex",
        label: "ChatGPT Codex",
        exes: &["codex.exe", "codex.cmd", "codex"],
    },
    Provider {
        id: "copilot",
        label: "GitHub Copilot",
        exes: &["copilot.exe", "copilot.cmd", "copilot"],
    },
];

pub fn providers() -> Vec<AiProvider> {
    PROVIDERS
        .iter()
        .map(|p| AiProvider {
            id: p.id.into(),
            label: p.label.into(),
            available: find_exe(p).is_some(),
        })
        .collect()
}

fn find_exe(p: &Provider) -> Option<PathBuf> {
    p.exes.iter().find_map(|e| which(e))
}

/// One way of running a provider. A later attempt is a plainer command line, tried when the CLI
/// rejects an option (CLIs change their flags between versions).
#[derive(Debug, PartialEq)]
struct Attempt {
    args: Vec<String>,
    stdin: Option<String>,
    /// The CLI writes its final answer to this file (cleaner than scraping its output).
    out_file: Option<PathBuf>,
}

/// The command lines for a provider. Pure so it can be tested without launching anything.
/// `data` is the diff and recent subjects; `flatten` joins lines for launchers that cannot take newlines in an argument.
fn attempts(id: &str, data: &str, scratch: &Path, flatten: bool) -> Vec<Attempt> {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let full = format!("{INSTRUCTIONS}\n\n{data}");
    match id {
        // Instructions replace Claude Code's own (long) system prompt; no tools, no MCP, no session file.
        "claude" => vec![
            Attempt {
                args: {
                    let mut a = s(&[
                        "-p",
                        "--model",
                        "haiku",
                        "--tools",
                        "",
                        "--no-session-persistence",
                        "--disable-slash-commands",
                        "--strict-mcp-config",
                        "--system-prompt",
                    ]);
                    a.push(INSTRUCTIONS.to_string());
                    a
                },
                stdin: Some(data.to_string()),
                out_file: None,
            },
            Attempt {
                args: s(&["-p"]),
                stdin: Some(full),
                out_file: None,
            },
        ],
        "codex" => {
            let out = scratch.join(format!("codex-{}-{}.txt", std::process::id(), nanos()));
            let with = |mut a: Vec<String>| {
                a.extend(["-o".into(), out.display().to_string(), "-".into()]);
                a
            };
            vec![
                Attempt {
                    args: with(s(&[
                        "exec",
                        "--skip-git-repo-check",
                        "--ephemeral",
                        "-c",
                        "model_reasoning_effort=\"low\"",
                    ])),
                    stdin: Some(full.clone()),
                    out_file: Some(out.clone()),
                },
                Attempt {
                    args: with(s(&["exec", "--skip-git-repo-check"])),
                    stdin: Some(full),
                    out_file: Some(out),
                },
            ]
        }
        "copilot" => {
            let prompt = if flatten { full.replace(['\r', '\n'], " ") } else { full };
            vec![Attempt {
                args: vec!["-s".into(), "-p".into(), prompt],
                stdin: None,
                out_file: None,
            }]
        }
        _ => Vec::new(),
    }
}

fn nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

/// Shrink a unified diff to what a model needs to name the change: file headers become one line,
/// index/mode noise goes, long lines are cut, and the total is capped (files that do not fit are listed by name).
pub fn compact_diff(raw: &str, budget: usize) -> String {
    let files: Vec<&str> = raw
        .split("diff --git ")
        .map(str::trim_end)
        .filter(|c| !c.is_empty())
        .collect();
    if files.is_empty() {
        return String::new();
    }
    let per_file = (budget / files.len()).max(MIN_PER_FILE);
    let mut out = String::new();
    let mut omitted: Vec<String> = Vec::new();
    for chunk in files {
        let mut lines = chunk.lines();
        let head = lines.next().unwrap_or("");
        // "a/x b/x" -> "x" (the new path).
        let name = head.rsplit_once(" b/").map(|(_, n)| n).unwrap_or(head).to_string();
        if out.len() >= budget {
            omitted.push(name);
            continue;
        }
        let mut file = format!("# {name}\n");
        for l in lines {
            if l.starts_with("index ")
                || l.starts_with("--- ")
                || l.starts_with("+++ ")
                || l.starts_with("similarity index")
                || l.starts_with("old mode")
                || l.starts_with("new mode")
            {
                continue;
            }
            let l = if l.starts_with("new file mode") {
                "(new file)"
            } else if l.starts_with("deleted file mode") {
                "(deleted)"
            } else {
                l
            };
            let line: String = if l.chars().count() > MAX_LINE {
                l.chars().take(MAX_LINE).collect::<String>() + "…"
            } else {
                l.to_string()
            };
            if file.len() + line.len() + 1 > per_file {
                file.push_str("…[cut]\n");
                break;
            }
            file.push_str(&line);
            file.push('\n');
        }
        out.push_str(&file);
    }
    if !omitted.is_empty() {
        out.push_str(&format!("(also changed: {})\n", omitted.join(", ")));
    }
    out
}

/// The data half of the prompt: recent subjects (style) and the compacted diff.
fn prompt_data(recent: &[String], diff: &str) -> String {
    let mut s = String::new();
    if !recent.is_empty() {
        s.push_str("Recent subjects:\n");
        for r in recent {
            s.push_str(&r.chars().take(72).collect::<String>());
            s.push('\n');
        }
        s.push('\n');
    }
    s.push_str("Diff:\n");
    s.push_str(diff);
    s
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for n in it.by_ref() {
                    if n.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// Turn what a CLI printed into a summary and description: no escape codes, code fences,
/// "Here is your message:" lead-in or wrapping quotes.
pub fn clean_output(raw: &str) -> Option<CommitSuggestion> {
    let text = strip_ansi(raw).replace('\r', "");
    let mut lines: Vec<&str> = text.lines().filter(|l| !l.trim_start().starts_with("```")).collect();
    while lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    if let Some(first) = lines.first() {
        let f = first.trim().to_ascii_lowercase();
        if f.ends_with(':') && (f.starts_with("here") || f.contains("commit message")) {
            lines.remove(0);
        }
    }
    while lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    let first = lines.first()?;
    let summary: String = first
        .trim()
        .trim_matches(|c| c == '"' || c == '\'' || c == '`')
        .chars()
        .take(72)
        .collect();
    if summary.trim().is_empty() {
        return None;
    }
    let description = lines[1..].join("\n").trim().to_string();
    Some(CommitSuggestion {
        summary: summary.trim().to_string(),
        description,
    })
}

struct Ran {
    code: i32,
    stdout: String,
    stderr: String,
}

/// Arguments as shown in the command log: a long one is the prompt (it can hold the whole diff), so only its size is kept.
fn log_args(a: &Attempt) -> Vec<String> {
    a.args
        .iter()
        .map(|x| {
            if x.chars().count() > 200 {
                format!("<{} chars>", x.chars().count())
            } else {
                x.clone()
            }
        })
        .collect()
}

fn run(exe: &Path, a: &Attempt, cwd: &Path, log: &CommandLog) -> AppResult<Ran> {
    let program = exe.file_stem().and_then(|s| s.to_str()).unwrap_or("ai-cli");
    let args = log_args(a);
    let mut cmd = Command::new(exe);
    cmd.args(&a.args)
        .current_dir(cwd)
        .stdin(if a.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| AppError::Unknown(format!("could not start {}: {e}", exe.display())))?;
    if let (Some(text), Some(mut stdin)) = (a.stdin.clone(), child.stdin.take()) {
        std::thread::spawn(move || {
            let _ = stdin.write_all(text.as_bytes());
        });
    }
    let drain = |r: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut buf);
            }
            String::from_utf8_lossy(&buf).into_owned()
        })
    };
    let out = drain(child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>));
    let err = drain(child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if start.elapsed() > TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                log.record_cli(
                    program,
                    &args,
                    cwd,
                    start,
                    None,
                    &format!("timed out after {}s", TIMEOUT.as_secs()),
                );
                return Err(AppError::Unknown(format!(
                    "{} did not answer within {} seconds",
                    exe.file_stem().and_then(|s| s.to_str()).unwrap_or("the AI CLI"),
                    TIMEOUT.as_secs()
                )));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(AppError::Unknown(e.to_string())),
        }
    };
    let stderr = err.join().unwrap_or_default();
    log.record_cli(program, &args, cwd, start, status.code(), &stderr);
    Ok(Ran {
        code: status.code().unwrap_or(-1),
        stdout: out.join().unwrap_or_default(),
        stderr,
    })
}

/// The CLI did not understand an option we passed (as opposed to failing at the task).
fn rejected_option(stderr: &str) -> bool {
    let s = stderr.to_ascii_lowercase();
    [
        "unknown option",
        "unknown argument",
        "unexpected argument",
        "unrecognized",
        "unknown flag",
        "invalid option",
    ]
    .iter()
    .any(|m| s.contains(m))
}

fn fail_message(label: &str, stderr: &str) -> String {
    let tail: String = stderr
        .trim()
        .lines()
        .rev()
        .take(3)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join(" ");
    let tail: String = tail.chars().take(300).collect();
    let low = stderr.to_ascii_lowercase();
    if ["login", "log in", "sign in", "auth", "unauthorized", "401", "api key"]
        .iter()
        .any(|m| low.contains(m))
    {
        format!("{label} is not signed in. Run it once in a terminal to sign in. ({tail})")
    } else if tail.is_empty() {
        format!("{label} failed without saying why")
    } else {
        format!("{label} failed: {tail}")
    }
}

impl Repo {
    /// Ask `provider` for a commit message for what is staged.
    pub fn suggest_commit_message(&self, provider: &str) -> AppResult<CommitSuggestion> {
        let p = PROVIDERS
            .iter()
            .find(|p| p.id == provider)
            .ok_or_else(|| AppError::InvalidArgument(format!("unknown AI provider: {provider}")))?;
        let exe = find_exe(p).ok_or_else(|| AppError::InvalidArgument(format!("{} was not found on PATH", p.label)))?;

        let mut args: Vec<&str> = vec!["diff", "--cached", "-U1", "--no-color", "--no-ext-diff", "--", "."];
        // Generated files cost tokens and say nothing about intent.
        args.extend([
            ":(exclude)*.lock",
            ":(exclude)*package-lock.json",
            ":(exclude)pnpm-lock.yaml",
            ":(exclude)*.min.js",
            ":(exclude)*.map",
            ":(exclude)*.svg",
        ]);
        let raw = self.git.read(&self.root, args)?.stdout_str();
        let diff = compact_diff(&raw, DIFF_BUDGET);
        let diff = if diff.is_empty() {
            // Only generated files are staged: names are all we send.
            let names = self
                .git
                .read(&self.root, ["diff", "--cached", "--name-only"])?
                .stdout_str();
            if names.trim().is_empty() {
                return Err(AppError::InvalidArgument("nothing is staged".into()));
            }
            format!(
                "(generated files only)\n{}",
                names.lines().take(20).collect::<Vec<_>>().join("\n")
            )
        } else {
            diff
        };
        let recent: Vec<String> = self
            .git
            .read(&self.root, ["log", "-n", &RECENT.to_string(), "--format=%s"])
            .map(|o| o.stdout_str().lines().map(str::to_string).collect())
            .unwrap_or_default();
        let data = prompt_data(&recent, &diff);

        // An empty folder keeps the CLI from loading this project's CLAUDE.md, AGENTS.md or similar.
        let scratch = std::env::temp_dir().join("lazier-git-ai");
        std::fs::create_dir_all(&scratch).map_err(|e| AppError::Unknown(e.to_string()))?;
        let is_batch = exe
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));

        let mut last = String::new();
        for a in attempts(provider, &data, &scratch, is_batch) {
            let ran = run(&exe, &a, &scratch, self.git.log());
            let text = match &ran {
                Ok(r) if r.code == 0 => a
                    .out_file
                    .as_ref()
                    .and_then(|f| std::fs::read_to_string(f).ok())
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| r.stdout.clone()),
                _ => String::new(),
            };
            if let Some(f) = &a.out_file {
                let _ = std::fs::remove_file(f);
            }
            let r = ran?;
            if r.code == 0 {
                return clean_output(&text)
                    .ok_or_else(|| AppError::Unknown(format!("{} returned no message", p.label)));
            }
            last = fail_message(p.label, &r.stderr);
            if !rejected_option(&r.stderr) {
                break;
            }
        }
        Err(AppError::Unknown(last))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/src/a.rs b/src/a.rs\nindex 111..222 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,2 +1,2 @@ fn main\n-old\n+new\ndiff --git a/new.txt b/new.txt\nnew file mode 100644\nindex 000..333\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1 @@\n+hi\n";

    #[test]
    fn diff_noise_is_dropped() {
        let c = compact_diff(DIFF, 6000);
        assert_eq!(
            c,
            "# src/a.rs\n@@ -1,2 +1,2 @@ fn main\n-old\n+new\n# new.txt\n(new file)\n@@ -0,0 +1 @@\n+hi\n"
        );
        assert!(compact_diff("", 100).is_empty());
    }

    #[test]
    fn diff_is_capped_and_overflow_files_are_named() {
        let big = format!("diff --git a/big b/big\n@@ -1 +1 @@\n{}", "+x\n".repeat(5000));
        let many: String = (0..40)
            .map(|i| format!("diff --git a/f{i} b/f{i}\n@@ -1 +1 @@\n+{}\n", "y".repeat(100)))
            .collect();
        let c = compact_diff(&big, 1000);
        assert!(c.len() < 1200 && c.contains("[cut]"));
        let c = compact_diff(&many, 1000);
        assert!(c.len() < 1400, "{}", c.len());
        assert!(c.contains("also changed: "));
        let long = format!("diff --git a/m b/m\n@@ -1 +1 @@\n+{}\n", "z".repeat(5000));
        assert!(compact_diff(&long, 6000).len() < 400);
    }

    #[test]
    fn output_is_cleaned() {
        let s = clean_output("\u{1b}[32mHere is your commit message:\u{1b}[0m\n\n```\nAdd retry to fetch\n\n- Avoid flaky timeouts\n```\n");
        // The ANSI-wrapped lead-in is recognised once the codes are gone.
        assert_eq!(
            s,
            Some(CommitSuggestion {
                summary: "Add retry to fetch".into(),
                description: "- Avoid flaky timeouts".into()
            })
        );
        assert_eq!(clean_output("\"Fix typo\"\n").unwrap().summary, "Fix typo");
        assert_eq!(clean_output("feat: add x\n").unwrap().summary, "feat: add x");
        assert!(clean_output("  \n```\n```\n").is_none());
        assert_eq!(
            clean_output("x".repeat(200).as_str()).unwrap().summary.chars().count(),
            72
        );
    }

    #[test]
    fn prompts_are_small_and_per_provider() {
        let data = prompt_data(&["a".into(), "b".into()], "# f\n+x\n");
        assert_eq!(data, "Recent subjects:\na\nb\n\nDiff:\n# f\n+x\n");
        assert!(INSTRUCTIONS.len() < 320);
        let scratch = Path::new("/tmp");
        let c = attempts("claude", &data, scratch, false);
        assert_eq!(c.len(), 2);
        assert!(c[0].args.contains(&"--system-prompt".to_string()) && c[0].stdin.as_deref() == Some(data.as_str()));
        assert_eq!(c[1].args, ["-p"]);
        let x = attempts("codex", &data, scratch, false);
        assert!(x[0].out_file.is_some() && x[0].args.last().map(String::as_str) == Some("-"));
        let g = attempts("copilot", &data, scratch, true);
        assert!(g[0].stdin.is_none() && !g[0].args[2].contains('\n'));
        assert!(attempts("rm", &data, scratch, false).is_empty());
    }

    #[test]
    fn option_rejection_is_told_from_task_failure() {
        assert!(rejected_option("error: unknown option '--tools'"));
        assert!(rejected_option("Unrecognized arguments: --ephemeral"));
        assert!(!rejected_option("network unreachable"));
        assert!(fail_message("Claude Code", "Please run login").contains("not signed in"));
    }
}
