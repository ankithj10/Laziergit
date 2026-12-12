use serde::Serialize;
use ts_rs::TS;

pub type AppResult<T> = Result<T, AppError>;

/// Error taxonomy (plan 4.1). Each variant maps to a user-facing recovery hint in the UI.
#[derive(Debug, Clone, Serialize, TS, thiserror::Error)]
#[serde(tag = "kind", content = "detail")]
#[ts(export, export_to = "../../../src/lib/ipc/bindings/")]
pub enum AppError {
    #[error("git executable not found")]
    GitNotFound,
    #[error("git {found} is older than the minimum supported {required}")]
    GitTooOld { found: String, required: String },
    #[error("not a git repository: {0}")]
    NotARepo(String),
    #[error("repository is locked ({0})")]
    Locked(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("hook failed: {0}")]
    HookFailed(String),
    #[error("authentication failed: {0}")]
    Auth(String),
    #[error("network timeout: {0}")]
    NetworkTimeout(String),
    #[error("working tree has uncommitted changes: {0}")]
    DirtyWorktree(String),
    #[error("cancelled")]
    Cancelled,
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    #[error("{0}")]
    Unknown(String),
}

impl AppError {
    /// Classify git's stderr into the taxonomy.
    pub fn from_stderr(stderr: &str) -> Self {
        let s = stderr.trim();
        let l = s.to_ascii_lowercase();
        if l.contains("not a git repository") {
            AppError::NotARepo(s.to_string())
        } else if l.contains("index.lock") || l.contains("unable to create") && l.contains(".lock") {
            AppError::Locked(s.to_string())
        } else if l.contains("conflict") {
            AppError::Conflict(s.to_string())
        } else if l.contains("hook") && l.contains("declined") || l.contains("pre-commit hook") {
            AppError::HookFailed(s.to_string())
        } else if l.contains("authentication failed") || l.contains("permission denied (publickey)") {
            AppError::Auth(s.to_string())
        } else if l.contains("timed out") || l.contains("could not resolve host") {
            AppError::NetworkTimeout(s.to_string())
        } else if l.contains("would be overwritten") || l.contains("local changes") {
            AppError::DirtyWorktree(s.to_string())
        } else {
            AppError::Unknown(s.to_string())
        }
    }
}
