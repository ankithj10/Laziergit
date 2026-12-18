//! Hosting-provider links (GitHub, GitLab, Bitbucket, Azure DevOps, Gitea/Codeberg) from a remote
//! URL, and optional pull-request state through the `gh` (GitHub) or `az` (Azure DevOps) CLI. No network
//! access and no tokens here: links are only built, and the CLIs bring their own login.

use crate::repo::{check_arg, Repo};
use gt_core::{AppError, AppResult, HostingInfo, PrState};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    GitHub,
    GitLab,
    Bitbucket,
    Azure,
    Gitea,
}

impl Provider {
    pub fn id(self) -> &'static str {
        match self {
            Provider::GitHub => "github",
            Provider::GitLab => "gitlab",
            Provider::Bitbucket => "bitbucket",
            Provider::Azure => "azure",
            Provider::Gitea => "gitea",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "github" => Provider::GitHub,
            "gitlab" => Provider::GitLab,
            "bitbucket" => Provider::Bitbucket,
            "azure" | "azuredevops" => Provider::Azure,
            "gitea" | "codeberg" | "forgejo" => Provider::Gitea,
            _ => return None,
        })
    }

    /// Guess from the host name; self-hosted instances usually keep the product name in it.
    pub fn from_host(host: &str) -> Option<Self> {
        let h = host.to_ascii_lowercase();
        if h.contains("github") {
            Some(Provider::GitHub)
        } else if h.contains("gitlab") {
            Some(Provider::GitLab)
        } else if h.contains("bitbucket") {
            Some(Provider::Bitbucket)
        } else if h.contains("dev.azure.com") || h.ends_with("visualstudio.com") {
            Some(Provider::Azure)
        } else if h.contains("codeberg") || h.contains("gitea") || h.contains("forgejo") {
            Some(Provider::Gitea)
        } else {
            None
        }
    }
}

/// A remote URL broken into the parts links are built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteLoc {
    pub host: String,
    /// Path segments without a trailing `.git`.
    pub path: Vec<String>,
}

/// Understands `https://`, `http://`, `ssh://` and scp-like (`git@host:owner/repo`) URLs.
/// Credentials and ports are dropped; anything that is not a hosted-repo URL yields `None`.
pub fn parse_remote(url: &str) -> Option<RemoteLoc> {
    let url = url.trim();
    let (host, path) = if let Some((scheme, rest)) = url.split_once("://") {
        if !matches!(scheme, "https" | "http" | "ssh" | "git") {
            return None;
        }
        let (auth, path) = rest.split_once('/')?;
        let host = auth.rsplit('@').next()?;
        // Drop `:port`; for ssh:// an Azure host keeps its path layout either way.
        (host.split(':').next()?.to_string(), path.to_string())
    } else {
        // scp-like: [user@]host:path
        let (left, path) = url.split_once(':')?;
        // A single letter before the colon is a Windows drive, not a host.
        if left.contains('/') || left.len() < 2 || path.starts_with("//") {
            return None;
        }
        (left.rsplit('@').next()?.to_string(), path.to_string())
    };
    if host.is_empty() || host.contains(char::is_whitespace) {
        return None;
    }
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let segs: Vec<String> = path.split('/').filter(|s| !s.is_empty()).map(str::to_string).collect();
    if segs.len() < 2 {
        return None;
    }
    Some(RemoteLoc {
        host: host.to_ascii_lowercase(),
        path: segs,
    })
}

/// Percent-encode a path segment or query value. `keep_slash` leaves `/` for branch names in paths.
fn enc(s: &str, keep_slash: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        let ok = b.is_ascii_alphanumeric() || b"-._~".contains(&b) || (keep_slash && b == b'/');
        if ok {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Links for `loc` on `provider`. `branch` is the head branch; `base` the branch a new request targets.
pub fn links(
    provider: Provider,
    loc: &RemoteLoc,
    remote: &str,
    branch: Option<&str>,
    base: Option<&str>,
) -> HostingInfo {
    let host = &loc.host;
    // The repository root URL and its provider-specific sub-paths.
    let repo_url = match provider {
        Provider::Azure => azure_repo_url(loc),
        _ => format!(
            "https://{host}/{}",
            loc.path.iter().map(|s| enc(s, false)).collect::<Vec<_>>().join("/")
        ),
    };
    let b = branch.map(|b| enc(b, true));
    let bq = branch.map(|b| enc(b, false));
    let (prs_url, branch_url, create) = match provider {
        Provider::GitHub => (
            format!("{repo_url}/pulls"),
            b.as_ref().map(|b| format!("{repo_url}/tree/{b}")),
            bq.as_ref().map(|_| match base {
                Some(base) => format!(
                    "{repo_url}/compare/{}...{}?expand=1",
                    enc(base, true),
                    b.as_ref().unwrap()
                ),
                None => format!("{repo_url}/compare/{}?expand=1", b.as_ref().unwrap()),
            }),
        ),
        Provider::GitLab => (
            format!("{repo_url}/-/merge_requests"),
            b.as_ref().map(|b| format!("{repo_url}/-/tree/{b}")),
            bq.as_ref().map(|q| {
                let mut u = format!("{repo_url}/-/merge_requests/new?merge_request%5Bsource_branch%5D={q}");
                if let Some(base) = base {
                    u.push_str(&format!("&merge_request%5Btarget_branch%5D={}", enc(base, false)));
                }
                u
            }),
        ),
        Provider::Bitbucket => (
            format!("{repo_url}/pull-requests"),
            b.as_ref().map(|b| format!("{repo_url}/branch/{b}")),
            bq.as_ref()
                .map(|q| format!("{repo_url}/pull-requests/new?source={q}&t=1")),
        ),
        Provider::Azure => (
            format!("{repo_url}/pullrequests"),
            bq.as_ref().map(|q| format!("{repo_url}?version=GB{q}")),
            bq.as_ref().map(|q| {
                let mut u = format!("{repo_url}/pullrequestcreate?sourceRef={q}");
                if let Some(base) = base {
                    u.push_str(&format!("&targetRef={}", enc(base, false)));
                }
                u
            }),
        ),
        Provider::Gitea => (
            format!("{repo_url}/pulls"),
            b.as_ref().map(|b| format!("{repo_url}/src/branch/{b}")),
            b.as_ref()
                .map(|b| format!("{repo_url}/compare/{}...{b}", enc(base.unwrap_or("main"), true))),
        ),
    };
    HostingInfo {
        provider: provider.id().to_string(),
        remote: remote.to_string(),
        repo_url,
        prs_url,
        pr_create_url: create,
        branch_url,
    }
}

fn azure_repo_url(loc: &RemoteLoc) -> String {
    // Azure clone URLs arrive already percent-encoded (`My%20Project`): decode before encoding.
    let p: Vec<String> = loc.path.iter().map(|s| enc(&dec(s), false)).collect();
    let ssh = loc.host.starts_with("ssh.") || loc.host.starts_with("vs-ssh.");
    if ssh && p.first().map(String::as_str) == Some("v3") && p.len() >= 4 {
        // ssh.dev.azure.com:v3/<org>/<project>/<repo> (older: vs-ssh.visualstudio.com)
        return format!("https://dev.azure.com/{}/{}/_git/{}", p[1], p[2], p[3]);
    }
    // https://dev.azure.com/<org>/<project>/_git/<repo> or <org>.visualstudio.com/<project>/_git/<repo>
    format!("https://{}/{}", loc.host, p.join("/"))
}

/// Undo percent-encoding; a `%` not followed by two hex digits is kept as it is.
fn dec(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = b
            .get(i + 1..i + 3)
            .filter(|h| b[i] == b'%' && h.iter().all(u8::is_ascii_hexdigit))
            .and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Link to one commit.
pub fn commit_url(info: &HostingInfo, oid: &str) -> String {
    match info.provider.as_str() {
        "gitlab" => format!("{}/-/commit/{oid}", info.repo_url),
        "bitbucket" => format!("{}/commits/{oid}", info.repo_url),
        "gitea" => format!("{}/commit/{oid}", info.repo_url),
        _ => format!("{}/commit/{oid}", info.repo_url),
    }
}

/// Only http(s) links without control characters may be handed to the OS.
pub fn is_safe_web_url(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Ask the operating system to open `url` in the default browser. Launched without a shell.
pub fn open_url(url: &str) -> AppResult<()> {
    if !is_safe_web_url(url) {
        return Err(AppError::InvalidArgument("only http(s) links can be opened".into()));
    }
    let mut cmd;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd = Command::new("rundll32.exe");
        cmd.args(["url.dll,FileProtocolHandler", url])
            .creation_flags(0x0800_0000);
    }
    #[cfg(target_os = "macos")]
    {
        cmd = Command::new("open");
        cmd.arg(url);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        cmd = Command::new("xdg-open");
        cmd.arg(url);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = cmd
        .spawn()
        .map_err(|e| AppError::Unknown(format!("could not open a browser: {e}")))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Parse `gh pr list --json number,title,state,url,isDraft`.
pub fn parse_gh_prs(raw: &str) -> Vec<PrState> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    Some(PrState {
                        number: p.get("number")?.as_u64()? as u32,
                        title: p.get("title")?.as_str()?.to_string(),
                        state: p.get("state")?.as_str()?.to_string(),
                        draft: p.get("isDraft").and_then(|d| d.as_bool()).unwrap_or(false),
                        url: p.get("url")?.as_str().filter(|u| is_safe_web_url(u))?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Parse `az repos pr list --output json`. Azure reports `active`/`completed`/`abandoned`; these are
/// mapped to `OPEN`/`MERGED`/`CLOSED` to match `gh`. Page URLs are built from `repo_url`, the web
/// address of the repository: the list call leaves `repository.webUrl` null.
pub fn parse_az_prs(raw: &str, repo_url: &str) -> Vec<PrState> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    let number = p.get("pullRequestId")?.as_u64()? as u32;
                    let url = format!("{repo_url}/pullrequest/{number}");
                    let state = match p.get("status")?.as_str()? {
                        "active" => "OPEN",
                        "completed" => "MERGED",
                        "abandoned" => "CLOSED",
                        _ => return None,
                    };
                    Some(PrState {
                        number,
                        title: p.get("title")?.as_str()?.to_string(),
                        state: state.to_string(),
                        draft: p.get("isDraft").and_then(|d| d.as_bool()).unwrap_or(false),
                        url: Some(url).filter(|u| is_safe_web_url(u))?,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

const GH_TIMEOUT: Duration = Duration::from_secs(15);

impl Repo {
    /// Remote used for links: the branch's own, else `origin`, else the first one.
    fn link_remote(&self, branch: Option<&str>) -> AppResult<String> {
        if let Some(b) = branch {
            check_arg("branch", b)?;
            if let Ok(o) = self
                .git
                .read(&self.root, ["config", "--get", &format!("branch.{b}.remote")])
            {
                let r = o.stdout_str().trim().to_string();
                if !r.is_empty() && r != "." {
                    return Ok(r);
                }
            }
        }
        let out = self.git.read(&self.root, ["remote"])?;
        let names = out.stdout_str();
        let mut it = names.lines().map(str::trim).filter(|l| !l.is_empty());
        let all: Vec<&str> = it.by_ref().collect();
        if all.contains(&"origin") {
            Ok("origin".into())
        } else {
            all.first()
                .map(|s| s.to_string())
                .ok_or_else(|| AppError::InvalidArgument("this repository has no remotes".into()))
        }
    }

    /// Default branch of `remote` as last fetched (`refs/remotes/<remote>/HEAD`).
    fn remote_default_branch(&self, remote: &str) -> Option<String> {
        let out = self
            .git
            .read(
                &self.root,
                ["symbolic-ref", "--short", &format!("refs/remotes/{remote}/HEAD")],
            )
            .ok()?;
        let s = out.stdout_str();
        s.trim().strip_prefix(&format!("{remote}/")).map(str::to_string)
    }

    /// Links for the repository (and `branch`, if given) on its hosting provider.
    /// Self-hosted domains the host name does not reveal can be named with
    /// `git config lazier-git.provider github|gitlab|bitbucket|azure|gitea`.
    pub fn hosting_info(&self, branch: Option<&str>) -> AppResult<HostingInfo> {
        let remote = self.link_remote(branch)?;
        check_arg("remote", &remote)?;
        let url = self.git.read(&self.root, ["remote", "get-url", &remote])?.stdout_str();
        let loc = parse_remote(&url)
            .ok_or_else(|| AppError::InvalidArgument(format!("remote {remote} is not a recognizable hosted URL")))?;
        let configured = self
            .git
            .read(&self.root, ["config", "--get", "lazier-git.provider"])
            .ok()
            .and_then(|o| Provider::from_id(&o.stdout_str()));
        let provider = configured.or_else(|| Provider::from_host(&loc.host)).ok_or_else(|| {
            AppError::InvalidArgument(format!(
                "cannot tell which hosting provider {} is; run `git config lazier-git.provider github|gitlab|bitbucket|azure|gitea`",
                loc.host
            ))
        })?;
        let base = self.remote_default_branch(&remote);
        Ok(links(provider, &loc, &remote, branch, base.as_deref()))
    }

    /// Links of one remote, when its URL and provider can be told.
    pub(crate) fn remote_links(&self, remote: &str) -> Option<HostingInfo> {
        let url = self
            .git
            .read(&self.root, ["remote", "get-url", remote])
            .ok()?
            .stdout_str();
        let loc = parse_remote(&url)?;
        let configured = self
            .git
            .read(&self.root, ["config", "--get", "lazier-git.provider"])
            .ok()
            .and_then(|o| Provider::from_id(&o.stdout_str()));
        let provider = configured.or_else(|| Provider::from_host(&loc.host))?;
        Some(links(provider, &loc, remote, None, None))
    }

    /// Whether the CLI this repository's provider needs for in-app pull requests is installed. Only looks
    /// on `PATH`: signing in is checked when the list is loaded.
    pub fn pr_cli_installed(&self) -> bool {
        let cli = match self
            .hosting_info(None)
            .ok()
            .and_then(|i| Provider::from_id(&i.provider))
        {
            Some(Provider::GitHub) => "gh",
            Some(Provider::Azure) => "az",
            _ => return false,
        };
        crate::editors::which(cli).is_some()
    }

    /// Pull requests for `branch` via the provider's CLI: `gh` for GitHub, `az repos` for Azure
    /// DevOps. `Ok(None)` means "unavailable" (no CLI, not logged in, other provider), not an error:
    /// the feature is optional.
    pub fn pr_state(&self, branch: &str) -> AppResult<Option<Vec<PrState>>> {
        check_arg("branch", branch)?;
        // Unrecognised remotes keep the original behaviour: let `gh` try.
        let info = self.hosting_info(None).ok();
        let provider = info
            .as_ref()
            .and_then(|i| Provider::from_id(&i.provider))
            .unwrap_or(Provider::GitHub);
        Ok(match provider {
            Provider::GitHub => self
                .run_cli(
                    "gh",
                    &[
                        "pr",
                        "list",
                        "--head",
                        branch,
                        "--state",
                        "all",
                        "--limit",
                        "5",
                        "--json",
                        "number,title,state,url,isDraft",
                    ],
                )
                .map(|raw| parse_gh_prs(&raw)),
            Provider::Azure => {
                // Azure is only ever chosen from `info`, so this cannot return early in practice.
                let Some(info) = info else { return Ok(None) };
                self.run_cli(
                    if cfg!(windows) { "az.cmd" } else { "az" },
                    &[
                        "repos",
                        "pr",
                        "list",
                        "--source-branch",
                        branch,
                        "--status",
                        "all",
                        "--top",
                        "5",
                        "--detect",
                        "true",
                        "--output",
                        "json",
                    ],
                )
                .map(|raw| parse_az_prs(&raw, &info.repo_url))
            }
            _ => None,
        })
    }

    /// Run a hosting CLI in the repository with prompts off and a timeout; `None` on any failure.
    fn run_cli(&self, program: &str, args: &[&str]) -> Option<String> {
        self.run_cli_checked(program, args, GH_TIMEOUT).ok()
    }

    /// Like `run_cli`, saying why it failed.
    pub(crate) fn run_cli_checked(&self, program: &str, args: &[&str], timeout: Duration) -> Result<String, CliError> {
        self.run_cli_env(program, args, &[], timeout)
    }

    /// `run_cli_checked` with extra environment variables.
    pub(crate) fn run_cli_env(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &str)],
        timeout: Duration,
    ) -> Result<String, CliError> {
        let mut cmd = Command::new(program);
        cmd.current_dir(&self.root)
            .args(args)
            .envs(env.iter().copied())
            .env("GH_PROMPT_DISABLED", "1")
            .env("AZURE_CORE_NO_COLOR", "1")
            .env("AZURE_CORE_COLLECT_TELEMETRY", "0")
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let started = Instant::now();
        let mut child = cmd.spawn().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => CliError::Missing,
            _ => CliError::Failed(e.to_string()),
        })?;
        // Both pipes are drained while waiting: a long listing would otherwise fill one and stall the CLI.
        let out = drain(child.stdout.take());
        let err = drain(child.stderr.take());
        let log_args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let log = |code: Option<i32>, stderr: &str| {
            self.git
                .log()
                .record_cli(program, &log_args, &self.root, started, code, stderr)
        };
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() > timeout => {
                    // `az` is a batch file: stopping only its shell would leave Python running.
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::CommandExt;
                        let _ = Command::new("taskkill")
                            .args(["/T", "/F", "/PID", &child.id().to_string()])
                            .creation_flags(0x0800_0000)
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .status();
                    }
                    let _ = child.kill();
                    let _ = child.wait();
                    log(None, &format!("timed out after {}s", timeout.as_secs()));
                    return Err(CliError::TimedOut);
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(40)),
                Err(e) => return Err(CliError::Failed(e.to_string())),
            }
        };
        let out = out.join().unwrap_or_default();
        let stderr = err.join().unwrap_or_default();
        log(status.code(), &stderr);
        if status.success() {
            Ok(out)
        } else {
            Err(CliError::Failed(stderr.trim().to_string()))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CliError {
    Missing,
    TimedOut,
    /// The CLI's error output.
    Failed(String),
}

fn drain(pipe: Option<impl std::io::Read + Send + 'static>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut p) = pipe {
            let _ = p.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(url: &str, branch: Option<&str>, base: Option<&str>) -> HostingInfo {
        let loc = parse_remote(url).expect("parse");
        let p = Provider::from_host(&loc.host).expect("provider");
        links(p, &loc, "origin", branch, base)
    }

    #[test]
    fn parses_the_common_url_shapes() {
        for u in [
            "https://github.com/o/r.git",
            "https://user:secret@github.com/o/r",
            "git@github.com:o/r.git",
            "ssh://git@github.com:22/o/r.git",
        ] {
            let l = parse_remote(u).unwrap_or_else(|| panic!("{u}"));
            assert_eq!(
                (l.host.as_str(), l.path.join("/").as_str()),
                ("github.com", "o/r"),
                "{u}"
            );
        }
        assert!(parse_remote("C:/work/repo").is_none());
        assert!(parse_remote("/srv/git/repo.git").is_none());
        assert!(parse_remote("ext::sh -c evil").is_none());
        assert!(parse_remote("file:///srv/repo.git").is_none());
    }

    #[test]
    fn github_links() {
        let i = info("git@github.com:o/r.git", Some("feat/x y"), Some("main"));
        assert_eq!(i.repo_url, "https://github.com/o/r");
        assert_eq!(
            i.pr_create_url.unwrap(),
            "https://github.com/o/r/compare/main...feat/x%20y?expand=1"
        );
        assert_eq!(i.branch_url.unwrap(), "https://github.com/o/r/tree/feat/x%20y");
        assert_eq!(i.prs_url, "https://github.com/o/r/pulls");
    }

    #[test]
    fn gitlab_keeps_subgroups_and_encodes_the_query() {
        let i = info(
            "https://gitlab.example.com/g/sub/r.git",
            Some("fix/a#1"),
            Some("develop"),
        );
        assert_eq!(i.repo_url, "https://gitlab.example.com/g/sub/r");
        assert_eq!(
            i.pr_create_url.unwrap(),
            "https://gitlab.example.com/g/sub/r/-/merge_requests/new?merge_request%5Bsource_branch%5D=fix%2Fa%231&merge_request%5Btarget_branch%5D=develop"
        );
    }

    #[test]
    fn bitbucket_and_gitea_links() {
        let b = info("https://bitbucket.org/team/r.git", Some("f"), None);
        assert_eq!(
            b.pr_create_url.unwrap(),
            "https://bitbucket.org/team/r/pull-requests/new?source=f&t=1"
        );
        let g = info("https://codeberg.org/u/r", Some("f"), Some("trunk"));
        assert_eq!(g.provider, "gitea");
        assert_eq!(
            g.pr_create_url.as_deref().unwrap(),
            "https://codeberg.org/u/r/compare/trunk...f"
        );
        assert_eq!(commit_url(&g, "abc"), "https://codeberg.org/u/r/commit/abc");
    }

    #[test]
    fn azure_ssh_and_https_land_on_the_same_page() {
        let a = info("git@ssh.dev.azure.com:v3/org/proj/repo", Some("f"), None);
        let b = info("https://org@dev.azure.com/org/proj/_git/repo", Some("f"), None);
        assert_eq!(a.repo_url, "https://dev.azure.com/org/proj/_git/repo");
        assert_eq!(b.repo_url, a.repo_url);
        assert_eq!(
            a.pr_create_url.unwrap(),
            "https://dev.azure.com/org/proj/_git/repo/pullrequestcreate?sourceRef=f"
        );
    }

    #[test]
    fn no_branch_means_no_branch_links() {
        let i = info("https://github.com/o/r", None, None);
        assert!(i.pr_create_url.is_none() && i.branch_url.is_none());
    }

    #[test]
    fn only_plain_web_urls_are_openable() {
        assert!(is_safe_web_url("https://github.com/o/r/pull/1"));
        for bad in [
            "file:///c:/windows/system32/calc.exe",
            "javascript:alert(1)",
            "https://a b",
            "ms-msdt:/id",
            "https://x\n",
        ] {
            assert!(!is_safe_web_url(bad), "{bad}");
        }
        assert!(open_url("calc.exe").is_err());
    }

    #[test]
    fn gh_output_is_parsed_defensively() {
        let v = parse_gh_prs(
            r#"[{"number":7,"title":"Add x","state":"OPEN","isDraft":true,"url":"https://github.com/o/r/pull/7"},
                {"number":8,"title":"bad link","state":"OPEN","url":"javascript:alert(1)"},{"title":"no number"}]"#,
        );
        assert_eq!(v.len(), 1);
        assert!(v[0].draft && v[0].number == 7);
        assert!(parse_gh_prs("not json").is_empty());
    }

    #[test]
    fn az_output_is_mapped_to_gh_shapes() {
        // As the list call returns it: `repository.webUrl` is null.
        let v = parse_az_prs(
            r#"[{"pullRequestId":12,"title":"Add y","status":"completed","isDraft":false,
                 "repository":{"name":"r","webUrl":null}},
                {"pullRequestId":13,"title":"wip","status":"active","isDraft":true,
                 "repository":{"name":"r","webUrl":null}},
                {"pullRequestId":14,"title":"x","status":"weird"}]"#,
            "https://dev.azure.com/o/p/_git/r",
        );
        assert_eq!(v.len(), 2);
        assert_eq!(
            (v[0].state.as_str(), v[0].url.as_str()),
            ("MERGED", "https://dev.azure.com/o/p/_git/r/pullrequest/12")
        );
        assert!(v[1].draft && v[1].state == "OPEN" && v[1].url.ends_with("/_git/r/pullrequest/13"));
        assert!(parse_az_prs("not json", "https://h/r").is_empty());
    }

    #[test]
    fn azure_encoded_and_legacy_ssh_remotes_link_correctly() {
        let a = info("https://org@dev.azure.com/org/My%20Project/_git/repo", None, None);
        assert_eq!(a.repo_url, "https://dev.azure.com/org/My%20Project/_git/repo");
        let b = info("org@vs-ssh.visualstudio.com:v3/org/My%20Project/repo", None, None);
        assert_eq!(b.repo_url, a.repo_url);
        assert_eq!(dec("100%_%zz"), "100%_%zz");
    }
}
