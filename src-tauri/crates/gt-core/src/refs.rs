use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct BranchEntry {
    /// Short name, e.g. `main` or `origin/main`.
    pub name: String,
    pub remote: bool,
    pub current: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// Upstream no longer exists.
    pub gone: bool,
    pub subject: String,
}

/// A local branch with no counterpart on any remote, offered for cleanup.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct OrphanBranch {
    pub name: String,
    /// Tip commit id, so a deleted branch can be recreated.
    pub oid: String,
    /// Had an upstream that no longer exists; otherwise it was never pushed.
    pub gone: bool,
    /// Commits on this branch that no remote-tracking branch contains.
    pub unpushed: u32,
    pub subject: String,
    /// Commit time of the tip, seconds since the Unix epoch.
    pub time: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct CommitEntry {
    pub oid: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    /// Author time, seconds since the Unix epoch.
    pub time: u32,
    /// Decorations: branch, tag and HEAD names pointing at this commit.
    pub refs: Vec<String>,
    pub subject: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct StashEntry {
    /// Position in the stash list; `0` is the newest (`stash@{0}`).
    pub index: u32,
    pub message: String,
    /// Creation time, seconds since the Unix epoch.
    pub time: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct TagEntry {
    pub name: String,
    /// Commit the tag ultimately points at.
    pub oid: String,
    pub annotated: bool,
    pub subject: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct RemoteEntry {
    pub name: String,
    /// URLs with embedded credentials masked.
    pub fetch_url: String,
    pub push_url: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct RemoteTag {
    pub name: String,
    pub oid: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct ReflogEntry {
    /// Position in the HEAD reflog; `0` is the newest (`HEAD@{0}`).
    pub index: u32,
    /// HEAD after this entry.
    pub oid: String,
    pub message: String,
    /// Seconds since the Unix epoch.
    pub time: u32,
    /// `undo` and `redo` mark entries written by this app's undo/redo; everything else is `action`.
    pub kind: String,
}

/// What Undo and Redo would do right now, for button labels. `None` means unavailable.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct UndoState {
    pub undo: Option<String>,
    pub redo: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct CommitFile {
    pub path: String,
    /// A, M, D, T ...
    pub status: String,
    /// Lines added and removed. `None` for binary files and where they were not counted.
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub enum TodoAction {
    Pick,
    /// Pick, then replace the message with `TodoItem::message`.
    Reword,
    /// Stop after applying so the commit can be changed; continue from the banner.
    Edit,
    Squash,
    Fixup,
    Drop,
}

/// One line of an interactive rebase, oldest commit first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct TodoItem {
    pub action: TodoAction,
    pub oid: String,
    /// Display only; ignored when a todo is applied.
    #[serde(default)]
    pub subject: String,
    /// New full message for `reword`.
    #[serde(default)]
    pub message: Option<String>,
}

/// One line of `git blame`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct BlameLine {
    pub line: u32,
    /// Commit that last touched the line; all zeros for uncommitted changes.
    pub oid: String,
    pub author: String,
    pub time: u32,
    pub summary: String,
    pub content: String,
}

/// Two refs side by side: what each has that the other lacks, and the files that differ.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct Comparison {
    pub from: String,
    pub to: String,
    /// Commits reachable from `from` but not `to` (newest first, capped).
    pub only_from: Vec<CommitEntry>,
    pub only_to: Vec<CommitEntry>,
    /// Files whose content differs between the two trees.
    pub files: Vec<CommitFile>,
}

/// One verdict recorded in a bisect session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct BisectMark {
    /// `good`, `bad` or `skip`.
    pub verdict: String,
    pub oid: String,
    pub subject: String,
}

/// Where a bisect session stands.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct BisectState {
    pub active: bool,
    /// The commit currently checked out for testing.
    pub current: Option<String>,
    pub current_subject: Option<String>,
    pub marks: Vec<BisectMark>,
    /// Candidate commits still between the good and bad ends, once both are known.
    pub remaining: Option<u32>,
    /// Rough number of tests left (log2 of `remaining`).
    pub steps: Option<u32>,
    /// Set when git has pinned the first bad commit down.
    pub culprit: Option<BisectMark>,
}

/// One working tree of the repository, from `git worktree list`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct Worktree {
    pub path: String,
    pub head: String,
    /// Short branch name, `None` when detached or bare.
    pub branch: Option<String>,
    /// The worktree this repository was opened on.
    pub current: bool,
    pub locked: bool,
    /// Its folder is gone; `git worktree prune` would drop it.
    pub prunable: bool,
}

/// One submodule from `.gitmodules` plus its checked-out state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct Submodule {
    pub name: String,
    /// Relative to the repository root, with `/` separators.
    pub path: String,
    pub url: String,
    pub branch: Option<String>,
    /// Commit the superproject records for it.
    pub oid: String,
    /// `uninitialized`, `clean`, `moved` (checked out at a different commit than recorded) or `conflict`.
    pub state: String,
    /// The submodule's own working tree has uncommitted changes.
    pub dirty: bool,
    /// `git describe` of the checked-out commit, when there is one.
    pub describe: String,
}

/// A local branch stacked on the current one: its tip is one of the unpushed commits below HEAD.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub struct StackBranch {
    pub name: String,
    pub oid: String,
    pub subject: String,
    /// Remote-tracking branch, if configured.
    pub upstream: Option<String>,
    /// Has an upstream whose tip differs from this branch's tip.
    pub needs_push: bool,
}
