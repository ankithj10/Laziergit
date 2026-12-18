//! Domain types shared by the backend crates and exported to TypeScript.
//! No I/O lives here.

pub mod brand;
pub mod conflict;
pub mod diff;
pub mod error;
pub mod integrations;
pub mod refs;
pub mod status;

pub use conflict::{ConflictFile, ConflictSegment, Resolution};
pub use diff::{DiffLine, DiffOptions, DiffSpec, FileDiff, Hunk, HunkSelection, LineKind};
pub use error::{AppError, AppResult};
pub use integrations::{
    AiProvider, BlobDiff, CommandContext, CommandOutput, CommandPrompt, CommandResult, CommandSet, CommitSuggestion,
    CustomCommand, EditorPreset, HostingInfo, PrBody, PrBranch, PrChecks, PrDetails, PrInbox, PrRef, PrReviewer,
    PrState, PrWaiting, PrWaitingReport, PullRequest, Selection, UpdateInfo,
};
pub use refs::{
    BisectMark, BisectState, BlameLine, BranchEntry, CommitEntry, CommitFile, Comparison, OrphanBranch, ReflogEntry,
    RemoteEntry, RemoteTag, StackBranch, StashEntry, Submodule, TagEntry, TodoAction, TodoItem, UndoState, Worktree,
};
pub use status::{
    AuthPrompt, BranchInfo, ChangeKind, ChangeScope, CommandRecord, OpProgress, RepoChanged, RepoStatus, StatusEntry,
};
