//! Every identifier derived from the product name lives here so a rename is mechanical
//! (implementation plan section 3.1). "LazierGit" is the product name.

pub const DISPLAY_NAME: &str = "LazierGit";
/// GitHub `owner/name` that releases are published to; the updater reads them from here.
pub const RELEASE_REPO: &str = "ankithj10/Laziergit";
pub const CONFIG_FILE: &str = "lazier-git.toml";
pub const REPO_CONFIG_FILE: &str = ".lazier-git.toml";
pub const BACKUP_REF_NAMESPACE: &str = "refs/lazier-git/backup/";
pub const UNDO_REFLOG_PREFIX: &str = "lazier-git-undo:";
/// `GIT_REFLOG_ACTION` values: git appends its own detail, so these have no trailing colon.
pub const UNDO_REFLOG_ACTION: &str = "lazier-git-undo";
pub const REDO_REFLOG_ACTION: &str = "lazier-git-redo";
/// Message prefix of the stash that holds a nuked working tree, so it can be recovered.
pub const NUKE_STASH_PREFIX: &str = "lazier-git nuke backup";
pub const POLICY_DIR_NAME: &str = "LazierGit";
pub const ASKPASS_HELPER: &str = "lazier-git-askpass";
pub const TEMP_PREFIX: &str = "lazier-git-";
