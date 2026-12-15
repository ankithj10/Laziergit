//! Types for Phase 4: hosting links, editors, custom commands and image diffs.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Web links for a repository on a hosting provider, derived from a remote URL.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct HostingInfo {
    /// `github`, `gitlab`, `bitbucket`, `azure`, `gitea`.
    pub provider: String,
    pub remote: String,
    pub repo_url: String,
    pub prs_url: String,
    /// Page that opens a new pull/merge request for the branch; absent without a branch.
    pub pr_create_url: Option<String>,
    pub branch_url: Option<String>,
}

/// A pull request as reported by the optional `gh` or `az` CLI.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct PrState {
    pub number: u32,
    pub title: String,
    /// `OPEN`, `CLOSED` or `MERGED`.
    pub state: String,
    pub draft: bool,
    pub url: String,
}

/// Result of asking GitHub for the latest release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    /// The latest release is newer than the running app.
    pub available: bool,
    /// This build can replace itself (a Windows release build).
    pub can_install: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct EditorPreset {
    pub id: String,
    pub label: String,
    /// Found on this machine (PATH lookup); presets that are not found are still listed.
    pub available: bool,
}

/// Where a custom command is offered, mirroring lazygit's contexts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub enum CommandContext {
    Global,
    Files,
    Branches,
    Commits,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub enum CommandPrompt {
    /// Free text.
    Input {
        name: String,
        title: String,
        #[serde(default)]
        initial: String,
    },
    /// A yes/no gate; the value is `yes` or the run is aborted.
    Confirm { name: String, title: String },
    /// One of a set of options: fixed (`options`), or the lines a command prints (`from_command`, an
    /// argv with the same placeholders as `run`, limited to earlier prompts). Exactly one of the two.
    Menu {
        name: String,
        title: String,
        #[serde(default)]
        options: Vec<String>,
        #[serde(default)]
        from_command: Vec<String>,
    },
}

/// Where a successful command's output goes. A failed command always opens the dialog.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub enum CommandOutput {
    /// Show the output in a dialog (silent commands still skip it).
    #[default]
    Dialog,
    /// Show the first line of output as a notification.
    Toast,
    /// Do not show output; only the command log records the run.
    Silent,
}

impl CommandPrompt {
    pub fn name(&self) -> &str {
        match self {
            CommandPrompt::Input { name, .. }
            | CommandPrompt::Confirm { name, .. }
            | CommandPrompt::Menu { name, .. } => name,
        }
    }
}

/// A user-defined command. `run` is an argv vector (never a shell string); every element may use
/// `{{placeholder}}` substitutions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct CustomCommand {
    pub id: String,
    pub title: String,
    pub context: CommandContext,
    pub run: Vec<String>,
    #[serde(default)]
    pub prompts: Vec<CommandPrompt>,
    /// Ask for confirmation, showing the resolved command line, before running.
    #[serde(default)]
    pub confirm: bool,
    #[serde(default)]
    pub output: CommandOutput,
}

/// Commands visible for a repository plus the state of the repo-level file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct CommandSet {
    pub user: Vec<CustomCommand>,
    /// Commands from `.lazier-git/commands.json` in the repository. Empty until the repo is trusted.
    pub repo: Vec<CustomCommand>,
    /// The repository ships a commands file.
    pub has_repo_file: bool,
    pub repo_trusted: bool,
    /// Digest of the repo file the trust decision applies to.
    pub repo_digest: String,
    /// `policy.json` forbids custom commands (`"customCommands": "off"`); nothing is offered or run.
    pub disabled_by_policy: bool,
    /// Problems found while loading, shown to the user instead of silently ignored.
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct CommandResult {
    /// The argv that ran, after substitution.
    pub argv: Vec<String>,
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Both sides of a changed image as `data:` URLs, so the webview needs no file access.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct BlobDiff {
    pub old: Option<String>,
    pub new: Option<String>,
    #[ts(type = "number | null")]
    pub old_size: Option<u64>,
    #[ts(type = "number | null")]
    pub new_size: Option<u64>,
    /// One side is larger than the preview cap and was left out.
    pub too_large: bool,
}

/// What is selected in the UI when a custom command is launched; fills the `{{file}}`-style placeholders.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/", optional_fields)]
pub struct Selection {
    pub file: Option<String>,
    pub commit: Option<String>,
    pub branch: Option<String>,
    pub remote: Option<String>,
    pub tag: Option<String>,
}
