//! The pull request inbox: listing through `gh` (GitHub) or `az` (Azure DevOps), and preparing a local
//! branch for one. Signing in is left to those CLIs.

use crate::hosting::{is_safe_web_url, CliError, Provider};
use crate::repo::{check_arg, Repo};
use crate::runner::OpControl;
use gt_core::{AppError, AppResult, HostingInfo, PrBranch, PrChecks, PrInbox, PrReviewer, PullRequest};
use serde_json::Value;
use std::time::Duration;

const LIST_TIMEOUT: Duration = Duration::from_secs(45);

const GH_FIELDS: &str = "number,title,url,state,isDraft,author,headRefName,baseRefName,isCrossRepository,updatedAt,body,reviewRequests,latestReviews,reviewDecision,statusCheckRollup,mergeable,additions,deletions,changedFiles";

/// The inbox states, with what each CLI calls them.
fn states(state: &str) -> AppResult<(&'static str, &'static str)> {
    match state {
        "open" => Ok(("open", "active")),
        "merged" => Ok(("merged", "completed")),
        "closed" => Ok(("closed", "abandoned")),
        other => Err(AppError::InvalidArgument(format!(
            "unknown pull request state: {other}"
        ))),
    }
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn flag(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn count(v: &Value, key: &str) -> Option<u32> {
    v.get(key).and_then(Value::as_u64).map(|n| n as u32)
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// Totals of `statusCheckRollup`, which mixes check runs (`status`, `conclusion`) and commit statuses (`state`).
fn gh_checks(p: &Value) -> Option<PrChecks> {
    let all = list(p, "statusCheckRollup");
    if all.is_empty() {
        return None;
    }
    let mut c = PrChecks::default();
    for check in all {
        let mut result = text(check, "conclusion");
        if result.is_empty() {
            result = text(check, "state");
        }
        match result.as_str() {
            "SUCCESS" | "NEUTRAL" | "SKIPPED" => c.passed += 1,
            "" | "PENDING" | "EXPECTED" => c.running += 1,
            _ => c.failed += 1,
        }
    }
    Some(c)
}

fn gh_reviewers(p: &Value) -> Vec<PrReviewer> {
    let mut out: Vec<PrReviewer> = Vec::new();
    for r in list(p, "latestReviews") {
        let name = r.get("author").map(|a| text(a, "login")).unwrap_or_default();
        let status = match text(r, "state").as_str() {
            "APPROVED" => "approved",
            "CHANGES_REQUESTED" => "changes",
            _ => "pending",
        };
        if !name.is_empty() {
            out.push(PrReviewer {
                name,
                status: status.into(),
            });
        }
    }
    // A repeated request overrides the earlier review.
    for r in list(p, "reviewRequests") {
        let name = [text(r, "login"), text(r, "name"), text(r, "slug")]
            .into_iter()
            .find(|s| !s.is_empty());
        let Some(name) = name else { continue };
        out.retain(|x| x.name != name);
        out.push(PrReviewer {
            name,
            status: "pending".into(),
        });
    }
    out
}

/// Parse `gh pr list --json <GH_FIELDS>`.
pub fn parse_gh(raw: &str) -> AppResult<Vec<PullRequest>> {
    let v: Vec<Value> =
        serde_json::from_str(raw).map_err(|e| AppError::Unknown(format!("unexpected output from gh: {e}")))?;
    Ok(v.iter()
        .filter_map(|p| {
            let url = text(p, "url");
            if !is_safe_web_url(&url) {
                return None;
            }
            Some(PullRequest {
                number: count(p, "number")?,
                title: text(p, "title"),
                url,
                state: text(p, "state"),
                draft: flag(p, "isDraft"),
                author: p.get("author").map(|a| text(a, "login")).unwrap_or_default(),
                head: text(p, "headRefName"),
                base: text(p, "baseRefName"),
                fork: flag(p, "isCrossRepository"),
                updated: text(p, "updatedAt"),
                description: text(p, "body"),
                reviewers: gh_reviewers(p),
                review: match text(p, "reviewDecision").as_str() {
                    "APPROVED" => "approved",
                    "CHANGES_REQUESTED" => "changes",
                    "REVIEW_REQUIRED" => "required",
                    _ => "",
                }
                .into(),
                checks: gh_checks(p),
                conflicts: text(p, "mergeable") == "CONFLICTING",
                additions: count(p, "additions"),
                deletions: count(p, "deletions"),
                files: count(p, "changedFiles"),
                ..Default::default()
            })
        })
        .collect())
}

/// Parse `az repos pr list --output json`. `me` is the signed-in user's unique name (usually an email
/// address). Azure has no assignees or mentions here: "assigned" means being a reviewer.
pub fn parse_az(raw: &str, repo_url: &str, me: &str) -> AppResult<Vec<PullRequest>> {
    let v: Vec<Value> =
        serde_json::from_str(raw).map_err(|e| AppError::Unknown(format!("unexpected output from az: {e}")))?;
    let is_me = |who: &Value| !me.is_empty() && text(who, "uniqueName").eq_ignore_ascii_case(me);
    let branch = |p: &Value, key: &str| {
        let r = text(p, key);
        r.strip_prefix("refs/heads/").unwrap_or(&r).to_string()
    };
    Ok(v.iter()
        .filter_map(|p| {
            let number = count(p, "pullRequestId")?;
            let url = Some(format!("{repo_url}/pullrequest/{number}")).filter(|u| is_safe_web_url(u))?;
            let state = match text(p, "status").as_str() {
                "active" => "OPEN",
                "completed" => "MERGED",
                "abandoned" => "CLOSED",
                _ => return None,
            };
            let author = p.get("createdBy").cloned().unwrap_or_default();
            let mine = is_me(&author);
            let (mut assigned, mut waiting) = (false, false);
            let (mut approvals, mut blockers) = (0, 0);
            let reviewers = list(p, "reviewers")
                .iter()
                .map(|r| {
                    let vote = r.get("vote").and_then(Value::as_i64).unwrap_or(0);
                    if is_me(r) {
                        assigned = true;
                        waiting = vote == 0;
                    }
                    let status = if vote > 0 {
                        approvals += 1;
                        "approved"
                    } else if vote < 0 {
                        blockers += 1;
                        "changes"
                    } else {
                        "pending"
                    };
                    PrReviewer {
                        name: text(r, "displayName"),
                        status: status.into(),
                    }
                })
                .collect();
            let closed = text(p, "closedDate");
            Some(PullRequest {
                number,
                title: text(p, "title"),
                url,
                state: state.into(),
                draft: flag(p, "isDraft"),
                author: text(&author, "displayName"),
                head: branch(p, "sourceRefName"),
                base: branch(p, "targetRefName"),
                fork: p.get("forkSource").is_some_and(|f| !f.is_null()),
                updated: if closed.is_empty() {
                    text(p, "creationDate")
                } else {
                    closed
                },
                description: text(p, "description"),
                reviewers,
                review: if blockers > 0 {
                    "changes"
                } else if approvals > 0 {
                    "approved"
                } else {
                    ""
                }
                .into(),
                conflicts: text(p, "mergeStatus") == "conflicts",
                mine,
                assigned,
                review_requested: waiting && !mine && state == "OPEN",
                ..Default::default()
            })
        })
        .collect())
}

/// A CLI failure in words that say what to do about it.
fn explain(provider: Provider, e: CliError) -> AppError {
    let (name, install, login) = match provider {
        Provider::Azure => (
            "Azure CLI (az)",
            "Install it from https://aka.ms/azure-cli and run `az extension add --name azure-devops`.",
            "az login",
        ),
        _ => (
            "GitHub CLI (gh)",
            "Install it from https://cli.github.com.",
            "gh auth login",
        ),
    };
    match e {
        CliError::Missing => AppError::Unknown(format!(
            "The {name} was not found. {install} Then sign in with `{login}` and restart the app."
        )),
        CliError::TimedOut => AppError::NetworkTimeout(format!("the {name} did not answer in time")),
        CliError::Failed(msg) => {
            let head: String = msg.chars().take(600).collect();
            AppError::Unknown(format!(
                "The {name} reported an error. If you are not signed in, run `{login}`.\n{head}"
            ))
        }
    }
}

impl Repo {
    /// Pull requests of this repository in one state (`open`, `merged` or `closed`).
    pub fn pull_requests(&self, state: &str) -> AppResult<PrInbox> {
        let (gh_state, az_state) = states(state)?;
        let info = self.hosting_info(None)?;
        let items = match Provider::from_id(&info.provider) {
            Some(Provider::GitHub) => self.gh_inbox(gh_state)?,
            Some(Provider::Azure) => self.az_inbox(az_state, &info)?,
            _ => {
                return Err(AppError::InvalidArgument(
                    "the pull request list supports GitHub and Azure DevOps repositories".into(),
                ))
            }
        };
        Ok(PrInbox {
            provider: info.provider,
            items,
        })
    }

    /// The listing itself plus one search per relation to the user, run side by side and merged. The
    /// searches let GitHub resolve `@me`, team review requests included.
    fn gh_inbox(&self, state: &str) -> AppResult<Vec<PullRequest>> {
        // GitHub counts merged requests as closed; the two have their own tabs here.
        let unmerged = if state == "closed" { "is:unmerged " } else { "" };
        let queries = ["", "author:@me", "review-requested:@me", "assignee:@me", "mentions:@me"];
        let results: Vec<AppResult<Vec<PullRequest>>> = std::thread::scope(|s| {
            let handles: Vec<_> = queries
                .iter()
                .map(|q| {
                    s.spawn(move || {
                        let search = format!("{unmerged}{q}").trim().to_string();
                        let mut args = vec!["pr", "list", "--state", state, "--limit", "50", "--json", GH_FIELDS];
                        if !search.is_empty() {
                            args.extend(["--search", search.as_str()]);
                        }
                        let raw = self
                            .run_cli_checked("gh", &args, LIST_TIMEOUT)
                            .map_err(|e| explain(Provider::GitHub, e))?;
                        parse_gh(&raw)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .unwrap_or_else(|_| Err(AppError::Unknown("listing pull requests failed".into())))
                })
                .collect()
        });
        let mut results = results.into_iter();
        let mut items = results.next().unwrap_or_else(|| Ok(Vec::new()))?;
        for (query, found) in queries.iter().skip(1).zip(results) {
            for p in found? {
                let i = match items.iter().position(|x| x.number == p.number) {
                    Some(i) => i,
                    None => {
                        items.push(p);
                        items.len() - 1
                    }
                };
                let it = &mut items[i];
                match *query {
                    "author:@me" => it.mine = true,
                    "review-requested:@me" => it.review_requested = true,
                    "assignee:@me" => it.assigned = true,
                    _ => it.mentioned = true,
                }
            }
        }
        Ok(items)
    }

    fn az_inbox(&self, status: &str, info: &HostingInfo) -> AppResult<Vec<PullRequest>> {
        let az = if cfg!(windows) { "az.cmd" } else { "az" };
        let args = [
            "repos", "pr", "list", "--status", status, "--top", "100", "--detect", "true", "--output", "json",
        ];
        let raw = self
            .run_cli_checked(az, &args, LIST_TIMEOUT)
            .map_err(|e| explain(Provider::Azure, e))?;
        // `az devops login` (a token) leaves no account behind; the commit email is the next best guess.
        let me = self
            .run_cli_checked(
                az,
                &["account", "show", "--query", "user.name", "--output", "tsv"],
                LIST_TIMEOUT,
            )
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                self.git
                    .read(&self.root, ["config", "--get", "user.email"])
                    .ok()
                    .map(|o| o.stdout_str())
            })
            .unwrap_or_default();
        parse_az(&raw, &info.repo_url, me.trim())
    }

    /// The remote whose repository a pull request page belongs to. With a fork cloned, that can be
    /// `upstream` rather than `origin`. Anything that is not such a page of a configured remote is refused.
    pub fn pr_remote(&self, url: &str) -> AppResult<String> {
        if !is_safe_web_url(url) {
            return Err(AppError::InvalidArgument("not a web link".into()));
        }
        let wanted = url.to_ascii_lowercase();
        let remotes = self.git.read(&self.root, ["remote"])?.stdout_str();
        for remote in remotes.lines().map(str::trim).filter(|r| !r.is_empty()) {
            let Some(info) = self.remote_links(remote) else {
                continue;
            };
            let number = wanted
                .strip_prefix(&info.repo_url.to_ascii_lowercase())
                .and_then(|r| r.strip_prefix("/pull/").or_else(|| r.strip_prefix("/pullrequest/")));
            if number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
                return Ok(remote.to_string());
            }
        }
        Err(AppError::InvalidArgument(format!(
            "no remote of this repository matches {url}"
        )))
    }

    /// Fetch a pull request and leave a local branch ready to be checked out. See [`Repo::prepare_branch`].
    pub fn prepare_pr_branch(
        &self,
        number: u32,
        url: &str,
        head: &str,
        fork: bool,
        ctl: &OpControl,
    ) -> AppResult<PrBranch> {
        if fork && url.to_ascii_lowercase().contains("/pullrequest/") {
            return Err(AppError::InvalidArgument(
                "pull requests from forks cannot be checked out from Azure DevOps yet".into(),
            ));
        }
        let remote = self.pr_remote(url)?;
        self.prepare_branch(&remote, number, head, fork, ctl)
    }

    /// Fetch from `remote` and create the pull request's local branch, or move an existing one forward
    /// when that loses nothing. A request from a fork gets a `pr/<number>` branch.
    pub fn prepare_branch(
        &self,
        remote: &str,
        number: u32,
        head: &str,
        fork: bool,
        ctl: &OpControl,
    ) -> AppResult<PrBranch> {
        check_arg("remote", remote)?;
        let (branch, source, tip) = if fork {
            (
                format!("pr/{number}"),
                format!("refs/pull/{number}/head"),
                format!("refs/lazier-git/pr/{number}"),
            )
        } else {
            check_arg("branch", head)?;
            self.git
                .read(&self.root, ["check-ref-format", "--branch", head])
                .map_err(|_| AppError::InvalidArgument(format!("invalid branch name: {head}")))?;
            (
                head.to_string(),
                format!("refs/heads/{head}"),
                format!("refs/remotes/{remote}/{head}"),
            )
        };
        let spec = format!("+{source}:{tip}");
        self.git.write_streaming(
            &self.root,
            ["fetch", "--no-tags", "--progress", remote, spec.as_str()],
            ctl,
        )?;

        let local = format!("refs/heads/{branch}");
        let holder = self
            .worktrees()?
            .into_iter()
            .find(|w| w.branch.as_deref() == Some(branch.as_str()));
        let exists = self
            .git
            .read(&self.root, ["rev-parse", "-q", "--verify", local.as_str()])
            .is_ok();
        let mut stale = false;
        if !exists {
            let track = if fork { "--no-track" } else { "--track" };
            self.git
                .write(&self.root, ["branch", track, branch.as_str(), tip.as_str()])?;
        } else if holder.as_ref().is_some_and(|w| w.current) {
            stale = self
                .git
                .write(&self.root, ["merge", "--ff-only", tip.as_str()])
                .is_err();
        } else {
            // Fetching from the repository itself moves a branch only forwards, and never a checked-out one.
            let forward = format!("{tip}:{local}");
            stale = self
                .git
                .write(&self.root, ["fetch", "--no-tags", ".", forward.as_str()])
                .is_err();
        }
        Ok(PrBranch {
            branch,
            stale,
            worktree: holder.filter(|w| !w.current).map(|w| w.path),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gh_listing_is_parsed() {
        let v = parse_gh(
            r#"[{"number":7,"title":"Add x","url":"https://github.com/o/r/pull/7","state":"OPEN","isDraft":false,
                "author":{"login":"ann"},"headRefName":"feat/x","baseRefName":"main","isCrossRepository":true,
                "reviewDecision":"CHANGES_REQUESTED","mergeable":"CONFLICTING","additions":5,
                "latestReviews":[{"author":{"login":"bo"},"state":"CHANGES_REQUESTED"},{"author":{"login":"cy"},"state":"APPROVED"}],
                "reviewRequests":[{"__typename":"User","login":"bo"},{"__typename":"Team","slug":"core"}],
                "statusCheckRollup":[{"status":"COMPLETED","conclusion":"SUCCESS"},{"status":"IN_PROGRESS","conclusion":""},
                    {"state":"FAILURE"}]},
               {"number":8,"url":"javascript:alert(1)"}]"#,
        )
        .unwrap();
        assert_eq!(v.len(), 1);
        let p = &v[0];
        assert!(p.fork && p.conflicts && p.review == "changes" && p.additions == Some(5));
        assert_eq!(
            p.checks,
            Some(PrChecks {
                passed: 1,
                failed: 1,
                running: 1
            })
        );
        let names: Vec<_> = p
            .reviewers
            .iter()
            .map(|r| (r.name.as_str(), r.status.as_str()))
            .collect();
        assert_eq!(names, [("cy", "approved"), ("bo", "pending"), ("core", "pending")]);
        assert!(parse_gh("boom").is_err());
    }

    #[test]
    fn az_listing_marks_the_users_part() {
        let raw = r#"[{"pullRequestId":3,"title":"t","status":"active","sourceRefName":"refs/heads/f/a",
            "targetRefName":"refs/heads/main","createdBy":{"displayName":"Bo","uniqueName":"bo@x.com"},
            "reviewers":[{"displayName":"Me","uniqueName":"Me@X.com","vote":0}],"mergeStatus":"conflicts","forkSource":null},
            {"pullRequestId":4,"title":"u","status":"active","createdBy":{"displayName":"Me","uniqueName":"me@x.com"},
            "reviewers":[{"displayName":"Bo","uniqueName":"bo@x.com","vote":-5}]}]"#;
        let v = parse_az(raw, "https://dev.azure.com/o/p/_git/r", "me@x.com").unwrap();
        assert!(v[0].assigned && v[0].review_requested && !v[0].mine && !v[0].fork && v[0].conflicts);
        assert_eq!((v[0].head.as_str(), v[0].base.as_str()), ("f/a", "main"));
        assert!(v[1].mine && !v[1].assigned && v[1].review == "changes");
        assert_eq!(v[1].url, "https://dev.azure.com/o/p/_git/r/pullrequest/4");
    }

    #[test]
    fn failures_say_what_to_do() {
        let m = explain(Provider::GitHub, CliError::Missing).to_string();
        assert!(m.contains("cli.github.com") && m.contains("gh auth login"));
        let az = explain(Provider::Azure, CliError::Failed("x".into())).to_string();
        assert!(az.contains("az login"));
    }
}
