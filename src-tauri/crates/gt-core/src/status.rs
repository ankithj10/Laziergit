use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct BranchInfo {
    /// Branch name, or `None` when HEAD is detached.
    pub head: Option<String>,
    /// Commit id HEAD points at; `None` on an unborn branch.
    pub oid: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub enum ChangeKind {
    Modified,
    Added,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
    Untracked,
    Conflicted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct StatusEntry {
    pub path: String,
    /// Original path for renames/copies.
    pub orig_path: Option<String>,
    /// Change in the index (staged), if any.
    pub staged: Option<ChangeKind>,
    /// Change in the working tree (unstaged), if any.
    pub unstaged: Option<ChangeKind>,
    /// Raw two-letter XY code, kept for conflicts and debugging.
    pub xy: String,
    pub submodule: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct RepoStatus {
    pub root: String,
    pub branch: BranchInfo,
    pub entries: Vec<StatusEntry>,
    /// An operation paused mid-way (`merging`, `rebasing`, `cherry-picking`, `reverting`), if any.
    pub operation: Option<String>,
    /// Progress of a paused rebase, e.g. `2/5`.
    pub step: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct CommandRecord {
    pub argv: Vec<String>,
    pub cwd: String,
    pub duration_ms: u32,
    pub exit_code: Option<i32>,
    pub stderr: String,
}

/// Slice of repository state that may have changed (plan 4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub enum ChangeScope {
    Status,
    Refs,
    Log,
    Stash,
}

/// Payload of the `repo://changed` event.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct RepoChanged {
    pub root: String,
    pub revision: u32,
    pub scopes: Vec<ChangeScope>,
}

/// Payload of the `op://progress` event: one progress line from a running network command.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct OpProgress {
    pub root: String,
    pub line: String,
}

/// Payload of the `auth://prompt` event: git needs a credential or passphrase from the user.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct AuthPrompt {
    pub id: u32,
    pub prompt: String,
}
