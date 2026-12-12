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
    CommandContext, CommandOutput, CommandPrompt, CommandResult, CommandSet, CustomCommand, EditorPreset, HostingInfo,
    BlobDiff, PrState, Selection,
};
pub use refs::{
    BisectMark, BisectState, BlameLine, BranchEntry, CommitEntry, Comparison, CommitFile, ReflogEntry, RemoteEntry, RemoteTag, StashEntry, TagEntry, TodoAction, TodoItem,
    StackBranch, Submodule, UndoState, Worktree,
};
pub use status::{
    AuthPrompt, BranchInfo, ChangeKind, ChangeScope, CommandRecord, OpProgress, RepoChanged, RepoStatus, StatusEntry,
};
