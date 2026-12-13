//! Custom commands. They are arbitrary code by design, so the rules are strict:
//! - definitions come only from files (the user's `commands.json` and the repository's
//!   `.lazier-git/commands.json`); the webview names a command by id and never supplies a command line;
//! - a command is an argv vector, never a shell string, so selected file or branch names cannot inject syntax;
//! - repository-supplied commands are ignored until the user trusts that exact file (SHA-256 of its
//!   bytes, remembered per repository), and trust ends when the file changes.

use crate::editors::which;
use crate::repo::Repo;
use gt_core::{AppError, AppResult, CommandPrompt, CommandResult, CommandSet, CustomCommand, Selection};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const BUILTINS: &[&str] = &["repo", "branch", "file", "commit", "commit_short", "remote", "tag"];
const RUN_TIMEOUT: Duration = Duration::from_secs(300);
const OUTPUT_CAP: usize = 64 * 1024;
const MENU_TIMEOUT: Duration = Duration::from_secs(15);
const MENU_MAX: usize = 200;

pub const REPO_FILE: &str = ".lazier-git/commands.json";
pub const POLICY_FILE: &str = "policy.json";

fn is_ident(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Names used as `{{name}}` in a template, or an error for a malformed placeholder.
fn placeholders(t: &str) -> Result<Vec<&str>, String> {
    let mut out = Vec::new();
    let mut rest = t;
    while let Some(i) = rest.find("{{") {
        let after = &rest[i + 2..];
        let j = after
            .find("}}")
            .ok_or_else(|| format!("unclosed placeholder in {t:?}"))?;
        let name = after[..j].trim();
        if !is_ident(name) {
            return Err(format!("bad placeholder {{{{{name}}}}} in {t:?}"));
        }
        out.push(name);
        rest = &after[j + 2..];
    }
    Ok(out)
}

pub fn validate(c: &CustomCommand) -> Result<(), String> {
    let ok_id = !c.id.is_empty() && c.id.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b));
    if !ok_id {
        return Err(format!(
            "command id {:?} may only use letters, digits, '_', '.' and '-'",
            c.id
        ));
    }
    if c.title.trim().is_empty() {
        return Err(format!("command {}: title is empty", c.id));
    }
    if c.run.is_empty() || c.run[0].trim().is_empty() {
        return Err(format!("command {}: run must start with a program name", c.id));
    }
    if c.run[0].contains("{{") {
        return Err(format!("command {}: the program itself cannot be a placeholder", c.id));
    }
    let mut seen: Vec<&str> = Vec::new();
    for p in &c.prompts {
        let n = p.name();
        if !is_ident(n) || BUILTINS.contains(&n) || seen.contains(&n) {
            return Err(format!(
                "command {}: prompt name {n:?} is invalid, reused or reserved",
                c.id
            ));
        }
        if let CommandPrompt::Menu {
            options, from_command, ..
        } = p
        {
            if options.is_empty() == from_command.is_empty() {
                return Err(format!(
                    "command {}: menu {n:?} needs exactly one of options or from_command",
                    c.id
                ));
            }
            if !from_command.is_empty() {
                if from_command[0].trim().is_empty() || from_command[0].contains("{{") {
                    return Err(format!(
                        "command {}: menu {n:?}: from_command must start with a program name",
                        c.id
                    ));
                }
                for a in from_command {
                    for name in placeholders(a).map_err(|e| format!("command {}: {e}", c.id))? {
                        if !BUILTINS.contains(&name) && !seen.contains(&name) {
                            return Err(format!(
                                "command {}: menu {n:?} cannot use {{{{{name}}}}}; only built-ins and earlier prompts",
                                c.id
                            ));
                        }
                    }
                }
            }
        }
        seen.push(n);
    }
    for a in &c.run {
        for name in placeholders(a).map_err(|e| format!("command {}: {e}", c.id))? {
            if !BUILTINS.contains(&name) && !seen.contains(&name) {
                return Err(format!("command {}: unknown placeholder {{{{{name}}}}}", c.id));
            }
        }
    }
    Ok(())
}

/// Parse a commands file. Invalid entries are reported and skipped; the rest still load.
pub fn parse_file(raw: &str, origin: &str) -> (Vec<CustomCommand>, Vec<String>) {
    let mut errors = Vec::new();
    let value: serde_json::Value = match serde_json::from_str(raw) {
        Ok(v) => v,
        Err(e) => return (Vec::new(), vec![format!("{origin}: {e}")]),
    };
    let Some(list) = value.get("commands").and_then(|c| c.as_array()) else {
        return (Vec::new(), vec![format!("{origin}: expected {{\"commands\": [...]}}")]);
    };
    let mut out: Vec<CustomCommand> = Vec::new();
    for (i, item) in list.iter().enumerate() {
        match serde_json::from_value::<CustomCommand>(item.clone()) {
            Ok(c) => match validate(&c) {
                Ok(()) if out.iter().any(|o| o.id == c.id) => errors.push(format!("{origin}: duplicate id {:?}", c.id)),
                Ok(()) => out.push(c),
                Err(e) => errors.push(format!("{origin}: {e}")),
            },
            Err(e) => errors.push(format!("{origin}: command #{}: {e}", i + 1)),
        }
    }
    (out, errors)
}

pub fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Remembers which repository command files the user approved, as `{ "<repo root>": "<digest>" }`.
pub struct TrustStore {
    path: PathBuf,
}

impl TrustStore {
    pub fn new(path: &Path) -> Self {
        TrustStore {
            path: path.to_path_buf(),
        }
    }

    fn load(&self) -> HashMap<String, String> {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn key(root: &Path) -> String {
        root.display().to_string().replace('\\', "/").to_lowercase()
    }

    pub fn is_trusted(&self, root: &Path, digest: &str) -> bool {
        self.load().get(&Self::key(root)).is_some_and(|d| d == digest)
    }

    pub fn trust(&self, root: &Path, digest: &str) -> AppResult<()> {
        let mut m = self.load();
        m.insert(Self::key(root), digest.to_string());
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| AppError::Unknown(e.to_string()))?;
        }
        let json = serde_json::to_string_pretty(&m).map_err(|e| AppError::Unknown(e.to_string()))?;
        std::fs::write(&self.path, json).map_err(|e| AppError::Unknown(format!("could not save trust: {e}")))
    }

    pub fn revoke(&self, root: &Path) -> AppResult<()> {
        let mut m = self.load();
        if m.remove(&Self::key(root)).is_some() {
            let json = serde_json::to_string_pretty(&m).map_err(|e| AppError::Unknown(e.to_string()))?;
            std::fs::write(&self.path, json).map_err(|e| AppError::Unknown(e.to_string()))?;
        }
        Ok(())
    }
}

/// Substitute `{{name}}` using `lookup`. Elements that become option-like are refused unless the
/// template itself began with `-`.
pub fn substitute(template: &str, lookup: &dyn Fn(&str) -> Result<String, String>) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        let j = after
            .find("}}")
            .ok_or_else(|| format!("unclosed placeholder in {template:?}"))?;
        out.push_str(&lookup(after[..j].trim())?);
        rest = &after[j + 2..];
    }
    out.push_str(rest);
    if out.contains('\0') {
        return Err("a value contains a NUL character".into());
    }
    if out.starts_with('-') && !template.starts_with('-') {
        return Err(format!("{out:?} would be read as an option; choose a different value"));
    }
    Ok(out)
}

/// What an administrator allows, from `policy.json` beside the user's `commands.json`:
/// `{"customCommands": "off" | "user" | "all"}`. Absent means `all`. An unreadable or unrecognised
/// policy fails closed (`off`), since a typo must not silently grant what was meant to be denied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandPolicy {
    Off,
    UserOnly,
    All,
}

pub fn command_policy(user_file: &Path) -> CommandPolicy {
    let Some(path) = user_file.parent().map(|d| d.join(POLICY_FILE)) else {
        return CommandPolicy::All;
    };
    let raw = match std::fs::read_to_string(&path) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return CommandPolicy::All,
        Err(_) => return CommandPolicy::Off,
    };
    match serde_json::from_str::<serde_json::Value>(&raw) {
        Ok(v) => match v.get("customCommands").map(|s| s.as_str()) {
            None => CommandPolicy::All,
            Some(Some("all")) => CommandPolicy::All,
            Some(Some("user")) => CommandPolicy::UserOnly,
            _ => CommandPolicy::Off,
        },
        Err(_) => CommandPolicy::Off,
    }
}

impl Repo {
    fn repo_file(&self) -> PathBuf {
        self.root.join(REPO_FILE)
    }

    /// Everything offered for this repository. Repo-level commands are included only when trusted.
    pub fn custom_commands(&self, user_file: &Path, trust: &Path) -> CommandSet {
        let mut set = CommandSet::default();
        let policy = command_policy(user_file);
        if policy == CommandPolicy::Off {
            set.disabled_by_policy = true;
            return set;
        }
        if let Ok(raw) = std::fs::read_to_string(user_file) {
            let (cmds, errs) = parse_file(&raw, "your commands.json");
            set.user = cmds;
            set.errors.extend(errs);
        }
        if policy == CommandPolicy::UserOnly {
            return set;
        }
        if let Ok(bytes) = std::fs::read(self.repo_file()) {
            set.has_repo_file = true;
            set.repo_digest = digest(&bytes);
            set.repo_trusted = TrustStore::new(trust).is_trusted(&self.root, &set.repo_digest);
            if set.repo_trusted {
                let (cmds, errs) = parse_file(&String::from_utf8_lossy(&bytes), REPO_FILE);
                set.repo = cmds;
                set.errors.extend(errs);
            }
        }
        set
    }

    /// The contents of the repo's commands file, so the trust prompt can show exactly what would run.
    pub fn repo_commands_source(&self) -> AppResult<String> {
        std::fs::read_to_string(self.repo_file())
            .map_err(|_| AppError::InvalidArgument("this repository has no commands file".into()))
    }

    /// Approve the repo's current commands file. `expected` must be the digest the user was shown.
    pub fn trust_repo_commands(&self, trust: &Path, expected: &str) -> AppResult<()> {
        let bytes = std::fs::read(self.repo_file())
            .map_err(|_| AppError::InvalidArgument("this repository has no commands file".into()))?;
        if digest(&bytes) != expected {
            return Err(AppError::InvalidArgument(
                "the commands file changed since it was shown; review it again".into(),
            ));
        }
        TrustStore::new(trust).trust(&self.root, expected)
    }

    pub fn revoke_repo_commands(&self, trust: &Path) -> AppResult<()> {
        TrustStore::new(trust).revoke(&self.root)
    }

    fn find_custom(&self, user_file: &Path, trust: &Path, source: &str, id: &str) -> AppResult<CustomCommand> {
        let set = self.custom_commands(user_file, trust);
        if set.disabled_by_policy {
            return Err(AppError::InvalidArgument(
                "custom commands are turned off by policy.json".into(),
            ));
        }
        let pool = match source {
            "user" => &set.user,
            "repo" => {
                if !set.repo_trusted {
                    return Err(AppError::InvalidArgument(
                        "this repository's commands are not trusted".into(),
                    ));
                }
                &set.repo
            }
            _ => return Err(AppError::InvalidArgument(format!("unknown command source: {source}"))),
        };
        pool.iter()
            .find(|c| c.id == id)
            .cloned()
            .ok_or_else(|| AppError::InvalidArgument(format!("no such command: {id}")))
    }

    /// The argv a command would run with, after prompts and selection are substituted.
    pub fn resolve_custom(
        &self,
        user_file: &Path,
        trust: &Path,
        source: &str,
        id: &str,
        sel: &Selection,
        answers: &HashMap<String, String>,
    ) -> AppResult<(CustomCommand, Vec<String>)> {
        let cmd = self.find_custom(user_file, trust, source, id)?;
        for p in &cmd.prompts {
            let v = answers.get(p.name());
            match (p, v) {
                (CommandPrompt::Confirm { .. }, Some(v)) if v == "yes" => {}
                (CommandPrompt::Confirm { title, .. }, _) => {
                    return Err(AppError::InvalidArgument(format!("not confirmed: {title}")))
                }
                // A menu fed by a command is not re-run here; its value is treated like typed input,
                // which the option-like check on substitution already covers.
                (
                    CommandPrompt::Menu {
                        options,
                        name,
                        from_command,
                        ..
                    },
                    Some(v),
                ) if from_command.is_empty() && !options.contains(v) => {
                    return Err(AppError::InvalidArgument(format!("{v:?} is not an option of {name}")))
                }
                (_, None) => return Err(AppError::InvalidArgument(format!("missing answer for {}", p.name()))),
                _ => {}
            }
        }
        let argv = self.substitute_argv(&cmd.run, sel, answers)?;
        Ok((cmd, argv))
    }

    fn substitute_argv(
        &self,
        template: &[String],
        sel: &Selection,
        answers: &HashMap<String, String>,
    ) -> AppResult<Vec<String>> {
        let branch = match &sel.branch {
            Some(b) => Some(b.clone()),
            None => self
                .git
                .read(&self.root, ["symbolic-ref", "--short", "-q", "HEAD"])
                .ok()
                .map(|o| o.stdout_str().trim().to_string())
                .filter(|b| !b.is_empty()),
        };
        let lookup = |name: &str| -> Result<String, String> {
            let need = |v: &Option<String>, what: &str| {
                v.clone().ok_or_else(|| format!("this command needs a selected {what}"))
            };
            match name {
                "repo" => Ok(self.root.display().to_string()),
                "branch" => need(&branch, "branch"),
                "file" => need(&sel.file, "file"),
                "commit" => need(&sel.commit, "commit"),
                "commit_short" => need(&sel.commit, "commit").map(|c| c.chars().take(8).collect()),
                "remote" => need(&sel.remote, "remote"),
                "tag" => need(&sel.tag, "tag"),
                other => answers
                    .get(other)
                    .cloned()
                    .ok_or_else(|| format!("no value for {other}")),
            }
        };
        template
            .iter()
            .map(|a| substitute(a, &lookup))
            .collect::<Result<Vec<_>, _>>()
            .map_err(AppError::InvalidArgument)
    }

    /// The choices of a menu prompt fed by a command: its output, one option per non-empty line.
    #[allow(clippy::too_many_arguments)]
    pub fn menu_options(
        &self,
        user_file: &Path,
        trust: &Path,
        source: &str,
        id: &str,
        prompt: &str,
        sel: &Selection,
        answers: &HashMap<String, String>,
    ) -> AppResult<Vec<String>> {
        let cmd = self.find_custom(user_file, trust, source, id)?;
        let from = cmd
            .prompts
            .iter()
            .find_map(|p| match p {
                CommandPrompt::Menu { name, from_command, .. } if name == prompt && !from_command.is_empty() => {
                    Some(from_command)
                }
                _ => None,
            })
            .ok_or_else(|| AppError::InvalidArgument(format!("{prompt:?} is not a command-fed menu of {id}")))?;
        let argv = self.substitute_argv(from, sel, answers)?;
        let (code, stdout, stderr) = self.exec_capture(&argv, MENU_TIMEOUT)?;
        if code != 0 {
            let why = stderr.trim();
            return Err(AppError::Unknown(format!(
                "{} exited with code {code}{}",
                argv[0],
                if why.is_empty() {
                    String::new()
                } else {
                    format!(": {why}")
                }
            )));
        }
        let mut out: Vec<String> = Vec::new();
        for line in stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if !out.iter().any(|o| o == line) {
                out.push(line.to_string());
            }
            if out.len() >= MENU_MAX {
                break;
            }
        }
        if out.is_empty() {
            return Err(AppError::InvalidArgument(format!("{} printed no options", argv[0])));
        }
        Ok(out)
    }

    /// Run `argv` in the repository with no stdin, capped output and a timeout, and log it.
    fn exec_capture(&self, argv: &[String], timeout: Duration) -> AppResult<(i32, String, String)> {
        let started = Instant::now();
        let exe = which(&argv[0]).unwrap_or_else(|| PathBuf::from(&argv[0]));
        let mut cmd = Command::new(exe);
        cmd.args(&argv[1..])
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| AppError::Unknown(format!("could not start {}: {e}", argv[0])))?;
        let drain = |mut r: Box<dyn Read + Send>| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 8192];
                while let Ok(n) = r.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    if buf.len() < OUTPUT_CAP {
                        buf.extend_from_slice(&chunk[..n.min(OUTPUT_CAP - buf.len())]);
                    }
                }
                String::from_utf8_lossy(&buf).into_owned()
            })
        };
        let out_t = drain(Box::new(child.stdout.take().expect("piped")));
        let err_t = drain(Box::new(child.stderr.take().expect("piped")));
        let code = loop {
            match child.try_wait() {
                Ok(Some(st)) => break st.code().unwrap_or(-1),
                Ok(None) if started.elapsed() > timeout => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(AppError::NetworkTimeout(format!(
                        "{} ran longer than {}s and was stopped",
                        argv[0],
                        timeout.as_secs()
                    )));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(30)),
                Err(e) => return Err(AppError::Unknown(e.to_string())),
            }
        };
        let stdout = out_t.join().unwrap_or_default();
        let stderr = err_t.join().unwrap_or_default();
        self.git.log().push(gt_core::CommandRecord {
            argv: argv.to_vec(),
            cwd: self.root.display().to_string(),
            duration_ms: started.elapsed().as_millis().min(u32::MAX as u128) as u32,
            exit_code: Some(code),
            stderr: stderr.chars().take(2000).collect(),
        });
        Ok((code, stdout, stderr))
    }

    pub fn run_custom(
        &self,
        user_file: &Path,
        trust: &Path,
        source: &str,
        id: &str,
        sel: &Selection,
        answers: &HashMap<String, String>,
    ) -> AppResult<CommandResult> {
        let (_, argv) = self.resolve_custom(user_file, trust, source, id, sel, answers)?;
        let (code, stdout, stderr) = self.exec_capture(&argv, RUN_TIMEOUT)?;
        Ok(CommandResult {
            argv,
            code,
            stdout,
            stderr,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(json: &str) -> CustomCommand {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn definitions_are_validated() {
        let ok = cmd(
            r#"{"id":"t","title":"T","context":"files","run":["echo","{{file}}","{{msg}}"],"prompts":[{"kind":"input","name":"msg","title":"Message"}]}"#,
        );
        assert!(validate(&ok).is_ok());
        for bad in [
            r#"{"id":"a b","title":"T","context":"global","run":["x"]}"#,
            r#"{"id":"t","title":"T","context":"global","run":[]}"#,
            r#"{"id":"t","title":"T","context":"global","run":["{{file}}"]}"#,
            r#"{"id":"t","title":"T","context":"global","run":["x","{{nope}}"]}"#,
            r#"{"id":"t","title":"T","context":"global","run":["x","{{file"]}"#,
            r#"{"id":"t","title":"T","context":"global","run":["x"],"prompts":[{"kind":"input","name":"file","title":"x"}]}"#,
            r#"{"id":"t","title":"T","context":"global","run":["x"],"prompts":[{"kind":"menu","name":"m","title":"x","options":[]}]}"#,
        ] {
            assert!(validate(&cmd(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_bad_entry_does_not_hide_the_good_ones() {
        let (cmds, errs) = parse_file(
            r#"{"commands":[{"id":"a","title":"A","context":"global","run":["git","status"]},
                            {"id":"a","title":"dup","context":"global","run":["x"]},
                            {"id":"b","title":"B","context":"nowhere","run":["x"]}]}"#,
            "f",
        );
        assert_eq!(cmds.len(), 1);
        assert_eq!(errs.len(), 2);
        assert_eq!(parse_file("[]", "f").1.len(), 1);
        assert_eq!(parse_file("{", "f").1.len(), 1);
    }

    #[test]
    fn values_cannot_turn_into_options() {
        let lookup = |n: &str| {
            Ok::<_, String>(if n == "file" {
                "-rf".to_string()
            } else {
                "ok".to_string()
            })
        };
        assert!(substitute("{{file}}", &lookup).is_err());
        assert_eq!(substitute("--path={{file}}", &lookup).unwrap(), "--path=-rf");
        assert_eq!(substitute("a-{{x}}-b", &lookup).unwrap(), "a-ok-b");
        assert!(substitute("{{x}", &lookup).is_err());
    }

    #[test]
    fn policy_fails_closed() {
        let dir = std::env::temp_dir().join(format!("lazier-git-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let user = dir.join("commands.json");
        assert_eq!(command_policy(&user), CommandPolicy::All);
        for (body, want) in [
            (r#"{}"#, CommandPolicy::All),
            (r#"{"customCommands":"all"}"#, CommandPolicy::All),
            (r#"{"customCommands":"user"}"#, CommandPolicy::UserOnly),
            (r#"{"customCommands":"off"}"#, CommandPolicy::Off),
            (r#"{"customCommands":"of"}"#, CommandPolicy::Off),
            (r#"{"customCommands":false}"#, CommandPolicy::Off),
            (r#"{"#, CommandPolicy::Off),
        ] {
            std::fs::write(dir.join(POLICY_FILE), body).unwrap();
            assert_eq!(command_policy(&user), want, "{body}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trust_is_per_repo_and_ends_when_the_file_changes() {
        let dir = std::env::temp_dir().join(format!("lazier-git-trust-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = TrustStore::new(&dir.join("trust.json"));
        let root = Path::new("C:/work/repo");
        let d1 = digest(b"one");
        assert!(!store.is_trusted(root, &d1));
        store.trust(root, &d1).unwrap();
        assert!(store.is_trusted(root, &d1));
        assert!(
            store.is_trusted(Path::new("c:\\work\\repo"), &d1),
            "case and slash style must not matter"
        );
        assert!(!store.is_trusted(root, &digest(b"two")));
        assert!(!store.is_trusted(Path::new("C:/work/other"), &d1));
        store.revoke(root).unwrap();
        assert!(!store.is_trusted(root, &d1));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
