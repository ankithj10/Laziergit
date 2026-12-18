//! The only surface the webview can call. No generic filesystem access is exposed, and the only shell is
//! `run_shell`, which backs the command log's prompt.

use crate::state::{AppState, RepoHandle};
use gt_core::{
    AiProvider, AppError, AppResult, BisectState, BlameLine, BlobDiff, BranchEntry, CommandRecord, CommandResult,
    CommandSet, CommitEntry, CommitFile, CommitSuggestion, Comparison, ConflictFile, DiffOptions, DiffSpec,
    EditorPreset, FileDiff, HostingInfo, HunkSelection, OpProgress, OrphanBranch, PrBody, PrBranch, PrDetails, PrInbox,
    PrState, PrWaitingReport, ReflogEntry, RemoteEntry, RemoteTag, RepoStatus, Resolution, Selection, StackBranch,
    StashEntry, Submodule, TagEntry, TodoItem, UndoState, UpdateInfo, Worktree,
};
use gt_git::OpControl;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{Emitter, Manager, State};

async fn blocking<T, F>(f: F) -> AppResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> AppResult<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| AppError::Unknown(format!("task failed: {e}")))?
}

fn reject_option_like(paths: &[String]) -> AppResult<()> {
    // Defence in depth: paths always follow `--`, but never pass option-looking input at all.
    match paths.iter().find(|p| p.starts_with('-') || p.contains('\0')) {
        Some(p) => Err(AppError::InvalidArgument(format!("invalid path: {p}"))),
        None => Ok(()),
    }
}

#[tauri::command]
pub async fn open_repo(app: tauri::AppHandle, state: State<'_, AppState>, path: String) -> AppResult<RepoStatus> {
    let handle = state.open(&app, &PathBuf::from(path))?;
    blocking(move || handle.repo.status()).await
}

/// Offered by the UI only after `open_repo` reported `NotARepo` and the user confirmed.
#[tauri::command]
pub async fn init_repo(app: tauri::AppHandle, state: State<'_, AppState>, path: String) -> AppResult<RepoStatus> {
    let handle = state.init(&app, &PathBuf::from(path))?;
    blocking(move || handle.repo.status()).await
}

#[tauri::command]
pub async fn close_repo(state: State<'_, AppState>, root: String) -> AppResult<()> {
    state.close(&root);
    Ok(())
}

#[tauri::command]
pub async fn get_status(state: State<'_, AppState>, root: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.status()).await
}

async fn mutate<T, F>(handle: Arc<RepoHandle>, f: F) -> AppResult<T>
where
    T: Send + 'static,
    F: FnOnce(&RepoHandle) -> AppResult<T> + Send + 'static,
{
    blocking(move || {
        let _guard = handle.op_lock.lock().unwrap_or_else(|e| e.into_inner());
        f(&handle)
    })
    .await
}

#[tauri::command]
pub async fn stage_paths(state: State<'_, AppState>, root: String, paths: Vec<String>) -> AppResult<RepoStatus> {
    reject_option_like(&paths)?;
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.stage(&paths)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn unstage_paths(state: State<'_, AppState>, root: String, paths: Vec<String>) -> AppResult<RepoStatus> {
    reject_option_like(&paths)?;
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.unstage(&paths)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn create_commit(
    state: State<'_, AppState>,
    root: String,
    summary: String,
    description: String,
    no_verify: bool,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.commit_opts(&summary, &description, false, no_verify)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub fn command_log(state: State<'_, AppState>) -> Vec<CommandRecord> {
    state.log.snapshot()
}

// ---- reads ----

#[tauri::command]
pub async fn get_diff(
    state: State<'_, AppState>,
    root: String,
    spec: DiffSpec,
    opts: DiffOptions,
) -> AppResult<FileDiff> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.diff_with(&spec, &opts)).await
}

#[tauri::command]
pub async fn list_branches(state: State<'_, AppState>, root: String) -> AppResult<Vec<BranchEntry>> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.branches()).await
}

#[tauri::command]
pub async fn log_page(
    state: State<'_, AppState>,
    root: String,
    skip: u32,
    count: u32,
    search: Option<String>,
    path: Option<String>,
    rev: Option<String>,
) -> AppResult<Vec<CommitEntry>> {
    let handle = state.get(&root)?;
    blocking(move || {
        handle
            .repo
            .log_page_filtered(skip, count, search.as_deref(), path.as_deref(), rev.as_deref())
    })
    .await
}

/// Reset to HEAD and remove untracked files, after saving everything as a recoverable stash.
#[tauri::command]
pub async fn nuke_working_tree(state: State<'_, AppState>, root: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.nuke_working_tree()?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn commit_files(state: State<'_, AppState>, root: String, oid: String) -> AppResult<Vec<CommitFile>> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.commit_files(&oid)).await
}

// ---- writes (all return fresh status) ----

#[tauri::command]
pub async fn amend_commit(
    state: State<'_, AppState>,
    root: String,
    summary: String,
    description: String,
    no_verify: bool,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.commit_opts(&summary, &description, true, no_verify)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn discard_paths(state: State<'_, AppState>, root: String, paths: Vec<String>) -> AppResult<RepoStatus> {
    reject_option_like(&paths)?;
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.discard(&paths)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn checkout_branch(
    state: State<'_, AppState>,
    root: String,
    name: String,
    remote: bool,
    autostash: bool,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        if autostash {
            h.repo.checkout_autostash(&name, remote)?;
        } else {
            h.repo.checkout(&name, remote)?;
        }
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn create_branch(
    state: State<'_, AppState>,
    root: String,
    name: String,
    start: Option<String>,
    checkout: bool,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.create_branch(&name, start.as_deref(), checkout)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn delete_branch(
    state: State<'_, AppState>,
    root: String,
    name: String,
    force: bool,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.delete_branch(&name, force)?;
        h.repo.status()
    })
    .await
}

/// Local branches that exist on no remote, for the cleanup dialog.
#[tauri::command]
pub async fn list_orphan_branches(state: State<'_, AppState>, root: String) -> AppResult<Vec<OrphanBranch>> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.orphan_branches()).await
}

#[tauri::command]
pub async fn delete_branches(state: State<'_, AppState>, root: String, names: Vec<String>) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.delete_branches(&names)?;
        h.repo.status()
    })
    .await
}

/// The branch that was checked out before the current one, for "switch back".
#[tauri::command]
pub async fn previous_branch(state: State<'_, AppState>, root: String) -> AppResult<Option<String>> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.previous_branch()).await
}

/// Track `upstream` from `branch`, or stop tracking when `upstream` is `None`.
#[tauri::command]
pub async fn set_branch_upstream(
    state: State<'_, AppState>,
    root: String,
    branch: String,
    upstream: Option<String>,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.set_upstream(&branch, upstream.as_deref())?;
        h.repo.status()
    })
    .await
}

/// Delete a branch on its remote (`origin/feature` → `git push origin --delete feature`).
#[tauri::command]
pub async fn delete_remote_branch(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    root: String,
    name: String,
) -> AppResult<RepoStatus> {
    network(app, state, root, move |h, ctl| h.repo.delete_remote_branch(&name, ctl)).await
}

/// Add paths to `.gitignore` (`local = false`) or to `.git/info/exclude` (`local = true`).
#[tauri::command]
pub async fn add_ignore(
    state: State<'_, AppState>,
    root: String,
    paths: Vec<String>,
    local: bool,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.add_ignore(&paths, local)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn rename_branch(
    state: State<'_, AppState>,
    root: String,
    old: String,
    new: String,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.rename_branch(&old, &new)?;
        h.repo.status()
    })
    .await
}

/// Stage (`stage = true`) or unstage selected hunks/lines of one file. `context` is the diff
/// context the UI is showing; it must match for the hunk headers to line up.
#[tauri::command]
pub async fn apply_selection(
    state: State<'_, AppState>,
    root: String,
    path: String,
    selection: Vec<HunkSelection>,
    stage: bool,
    context: u32,
) -> AppResult<RepoStatus> {
    reject_option_like(std::slice::from_ref(&path))?;
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.apply_selection(&path, &selection, stage, context)?;
        h.repo.status()
    })
    .await
}

// ---- rebase ----

/// A conflicting rebase returns `Conflict` and stays paused; the UI then shows continue/skip/abort.
#[tauri::command]
pub async fn rebase_onto(state: State<'_, AppState>, root: String, onto: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.rebase(&onto)?;
        h.repo.status()
    })
    .await
}

/// `action`: `continue`, `skip` or `abort`, for a paused rebase, cherry-pick or revert.
#[tauri::command]
pub async fn rebase_action(state: State<'_, AppState>, root: String, action: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.operation_action(&action)?;
        h.repo.status()
    })
    .await
}

// ---- history editing ----

/// The commits from `oid` to HEAD as an editable todo, oldest first.
#[tauri::command]
pub async fn rebase_plan(state: State<'_, AppState>, root: String, oid: String) -> AppResult<Vec<TodoItem>> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.rebase_plan(&oid)).await
}

/// The current branch's commits that are not on `onto`, as an editable todo, oldest first.
#[tauri::command]
pub async fn rebase_plan_onto(state: State<'_, AppState>, root: String, onto: String) -> AppResult<Vec<TodoItem>> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.rebase_plan_onto(&onto)).await
}

#[tauri::command]
pub async fn rebase_interactive_onto(
    state: State<'_, AppState>,
    root: String,
    onto: String,
    items: Vec<TodoItem>,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.rebase_interactive_onto(&onto, &items)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn commit_message(state: State<'_, AppState>, root: String, oid: String) -> AppResult<String> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.commit_message(&oid)).await
}

#[tauri::command]
pub async fn rebase_interactive(
    state: State<'_, AppState>,
    root: String,
    start: String,
    items: Vec<TodoItem>,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.rebase_interactive(&start, &items)?;
        h.repo.status()
    })
    .await
}

/// `action`: `drop`, `squash`, `fixup`, `reword`, `edit`, `move_up` or `move_down`.
#[tauri::command]
pub async fn edit_commit(
    state: State<'_, AppState>,
    root: String,
    oid: String,
    action: String,
    message: Option<String>,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.edit_commit(&oid, &action, message.as_deref())?;
        h.repo.status()
    })
    .await
}

/// `kind`: `fixup` or `amend`.
#[tauri::command]
pub async fn create_fixup(
    state: State<'_, AppState>,
    root: String,
    oid: String,
    kind: String,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.create_fixup(&oid, &kind)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn autosquash(state: State<'_, AppState>, root: String, oid: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.autosquash(&oid)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn amend_old_commit(state: State<'_, AppState>, root: String, oid: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.amend_old_commit(&oid)?;
        h.repo.status()
    })
    .await
}

/// Replay the commits after the marked `base` onto `onto`.
#[tauri::command]
pub async fn rebase_onto_base(
    state: State<'_, AppState>,
    root: String,
    onto: String,
    base: String,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.rebase_onto_base(&onto, &base)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn move_commits_to_branch(
    state: State<'_, AppState>,
    root: String,
    oid: String,
    name: String,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.move_commits_to_branch(&oid, &name)?;
        h.repo.status()
    })
    .await
}

/// The unpushed commit that the staged (else unstaged) changes belong in.
#[tauri::command]
pub async fn find_fixup_base(state: State<'_, AppState>, root: String) -> AppResult<String> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.find_fixup_base()).await
}

/// `author` is `Name <email>`; `None` resets it to the configured identity.
#[tauri::command]
pub async fn set_commit_author(
    state: State<'_, AppState>,
    root: String,
    oid: String,
    author: Option<String>,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.set_commit_author(&oid, author.as_deref())?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn add_co_author(
    state: State<'_, AppState>,
    root: String,
    oid: String,
    who: String,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.add_co_author(&oid, &who)?;
        h.repo.status()
    })
    .await
}

/// Cut the selected hunks or lines of `path` out of an old commit.
#[tauri::command]
pub async fn remove_from_commit(
    state: State<'_, AppState>,
    root: String,
    oid: String,
    path: String,
    selection: Vec<HunkSelection>,
    context: u32,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.remove_from_commit(&oid, &path, &selection, context)?;
        h.repo.status()
    })
    .await
}

/// Move the selected hunks or lines of `path` out of an old commit into the index (`new_message`
/// is `None`) or into a new commit placed right after it.
#[tauri::command]
pub async fn move_patch(
    state: State<'_, AppState>,
    root: String,
    oid: String,
    path: String,
    selection: Vec<HunkSelection>,
    context: u32,
    new_message: Option<String>,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        let dest = match new_message {
            Some(m) => gt_git::commit_tools::PatchDest::NewCommit(m),
            None => gt_git::commit_tools::PatchDest::Index,
        };
        h.repo.move_patch(&oid, &path, &selection, context, dest)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn list_worktrees(state: State<'_, AppState>, root: String) -> AppResult<Vec<Worktree>> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.worktrees()).await
}

#[tauri::command]
pub async fn add_worktree(
    state: State<'_, AppState>,
    root: String,
    path: String,
    start: Option<String>,
    new_branch: Option<String>,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.add_worktree(&path, start.as_deref(), new_branch.as_deref())?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn remove_worktree(
    state: State<'_, AppState>,
    root: String,
    path: String,
    force: bool,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.remove_worktree(&path, force)?;
        h.repo.status()
    })
    .await
}

/// Oldest first.
#[tauri::command]
pub async fn cherry_pick(state: State<'_, AppState>, root: String, oids: Vec<String>) -> AppResult<RepoStatus> {
    reject_option_like(&oids)?;
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.cherry_pick(&oids)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn revert_commits(state: State<'_, AppState>, root: String, oids: Vec<String>) -> AppResult<RepoStatus> {
    reject_option_like(&oids)?;
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.revert(&oids)?;
        h.repo.status()
    })
    .await
}

// ---- remotes and remote tags ----

#[tauri::command]
pub async fn list_remotes(state: State<'_, AppState>, root: String) -> AppResult<Vec<RemoteEntry>> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.remotes()).await
}

#[tauri::command]
pub async fn add_remote(state: State<'_, AppState>, root: String, name: String, url: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.add_remote(&name, &url)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn remove_remote(state: State<'_, AppState>, root: String, name: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.remove_remote(&name)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn rename_remote(
    state: State<'_, AppState>,
    root: String,
    old: String,
    new: String,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.rename_remote(&old, &new)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn set_remote_url(
    state: State<'_, AppState>,
    root: String,
    name: String,
    url: String,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.set_remote_url(&name, &url)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn fetch_one_remote(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    root: String,
    name: String,
) -> AppResult<RepoStatus> {
    network(app, state, root, move |h, ctl| h.repo.fetch_remote_with(&name, ctl)).await
}

#[tauri::command]
pub async fn list_remote_tags(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    root: String,
    remote: String,
) -> AppResult<Vec<RemoteTag>> {
    network_value(app, state, root, move |h, ctl| h.repo.remote_tags(&remote, ctl)).await
}

#[tauri::command]
pub async fn push_tag(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    root: String,
    remote: String,
    tag: String,
) -> AppResult<RepoStatus> {
    network(app, state, root, move |h, ctl| h.repo.push_tag(&remote, &tag, ctl)).await
}

#[tauri::command]
pub async fn delete_remote_tag(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    root: String,
    remote: String,
    tag: String,
) -> AppResult<RepoStatus> {
    network(app, state, root, move |h, ctl| {
        h.repo.delete_remote_tag(&remote, &tag, ctl)
    })
    .await
}

// ---- reflog, undo/redo ----

#[tauri::command]
pub async fn get_reflog(state: State<'_, AppState>, root: String, limit: u32) -> AppResult<Vec<ReflogEntry>> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.reflog(limit)).await
}

/// What the status bar shows next to the key hints: the git version in use.
#[derive(serde::Serialize)]
pub struct RepoMeta {
    pub git_version: String,
}

#[tauri::command]
pub async fn repo_meta(state: State<'_, AppState>, root: String) -> AppResult<RepoMeta> {
    let handle = state.get(&root)?;
    blocking(move || {
        let (a, b, c) = handle.repo.git().version;
        Ok(RepoMeta {
            git_version: format!("{a}.{b}.{c}"),
        })
    })
    .await
}

#[tauri::command]
pub async fn undo_state(state: State<'_, AppState>, root: String) -> AppResult<UndoState> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.undo_state()).await
}

#[tauri::command]
pub async fn undo(state: State<'_, AppState>, root: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.undo()?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn redo(state: State<'_, AppState>, root: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.redo()?;
        h.repo.status()
    })
    .await
}

// ---- conflicts ----

#[tauri::command]
pub async fn get_conflict(state: State<'_, AppState>, root: String, path: String) -> AppResult<ConflictFile> {
    reject_option_like(std::slice::from_ref(&path))?;
    let handle = state.get(&root)?;
    blocking(move || handle.repo.conflict_file(&path)).await
}

/// One resolution per conflict block, in file order; writes the file and stages it.
#[tauri::command]
pub async fn resolve_conflict(
    state: State<'_, AppState>,
    root: String,
    path: String,
    choices: Vec<Resolution>,
) -> AppResult<RepoStatus> {
    reject_option_like(std::slice::from_ref(&path))?;
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.resolve_conflict(&path, &choices)?;
        h.repo.status()
    })
    .await
}

/// `side`: `ours` or `theirs` for the whole file.
#[tauri::command]
pub async fn resolve_conflict_side(
    state: State<'_, AppState>,
    root: String,
    path: String,
    side: String,
) -> AppResult<RepoStatus> {
    reject_option_like(std::slice::from_ref(&path))?;
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.resolve_conflict_side(&path, &side)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn resolve_deleted(
    state: State<'_, AppState>,
    root: String,
    path: String,
    keep: bool,
) -> AppResult<RepoStatus> {
    reject_option_like(std::slice::from_ref(&path))?;
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.resolve_deleted(&path, keep)?;
        h.repo.status()
    })
    .await
}

// ---- stash, tags, merge, reset ----

#[tauri::command]
pub async fn list_stashes(state: State<'_, AppState>, root: String) -> AppResult<Vec<StashEntry>> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.stashes()).await
}

#[tauri::command]
pub async fn list_tags(state: State<'_, AppState>, root: String) -> AppResult<Vec<TagEntry>> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.tags()).await
}

#[tauri::command]
pub async fn stash_push(
    state: State<'_, AppState>,
    root: String,
    message: String,
    include_untracked: bool,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.stash_push(&message, include_untracked)?;
        h.repo.status()
    })
    .await
}

/// Stash with a scope (`all`, `tracked`, `staged`, `keep-index`), optionally limited to `paths`.
#[tauri::command]
pub async fn stash_push_scoped(
    state: State<'_, AppState>,
    root: String,
    message: String,
    scope: String,
    paths: Vec<String>,
) -> AppResult<RepoStatus> {
    reject_option_like(&paths)?;
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.stash_push_scoped(&message, &scope, &paths)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn stash_rename(
    state: State<'_, AppState>,
    root: String,
    index: u32,
    message: String,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.stash_rename(index, &message)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn stash_branch(state: State<'_, AppState>, root: String, index: u32, name: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.stash_branch(index, &name)?;
        h.repo.status()
    })
    .await
}

/// `action`: `apply`, `pop` or `drop`.
#[tauri::command]
pub async fn stash_action(
    state: State<'_, AppState>,
    root: String,
    index: u32,
    action: String,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        match action.as_str() {
            "apply" => h.repo.stash_apply(index)?,
            "pop" => h.repo.stash_pop(index)?,
            "drop" => h.repo.stash_drop(index)?,
            other => return Err(AppError::InvalidArgument(format!("unknown stash action: {other}"))),
        }
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn create_tag(
    state: State<'_, AppState>,
    root: String,
    name: String,
    target: Option<String>,
    message: String,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.create_tag(&name, target.as_deref(), &message)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn delete_tag(state: State<'_, AppState>, root: String, name: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.delete_tag(&name)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn merge_branch(
    state: State<'_, AppState>,
    root: String,
    branch: String,
    mode: String,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        // A conflict returns `Conflict`; the UI then refreshes and sees the paused merge.
        h.repo.merge(&branch, &mode)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn abort_merge(state: State<'_, AppState>, root: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.merge_abort()?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn reset_to(state: State<'_, AppState>, root: String, target: String, mode: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.reset(&target, &mode)?;
        h.repo.status()
    })
    .await
}

/// Run a network operation with progress events, cancellation and the askpass bridge.
async fn network<F>(app: tauri::AppHandle, state: State<'_, AppState>, root: String, f: F) -> AppResult<RepoStatus>
where
    F: FnOnce(&RepoHandle, &OpControl) -> AppResult<()> + Send + 'static,
{
    network_value(app, state, root, move |h, ctl| {
        f(h, ctl)?;
        h.repo.status()
    })
    .await
}

/// Same, for network calls that return data instead of fresh status.
async fn network_value<T, F>(app: tauri::AppHandle, state: State<'_, AppState>, root: String, f: F) -> AppResult<T>
where
    T: Send + 'static,
    F: FnOnce(&RepoHandle, &OpControl) -> AppResult<T> + Send + 'static,
{
    let handle = state.get(&root)?;
    let flag = state.begin_op(&root);
    let key = root.clone();
    let ctl = OpControl::new(flag, move |line| {
        let _ = app.emit(
            "op://progress",
            OpProgress {
                root: key.clone(),
                line: line.to_string(),
            },
        );
    });
    let result = mutate(handle, move |h| f(h, &ctl)).await;
    state.end_op(&root);
    result
}

#[tauri::command]
pub async fn fetch_remote(app: tauri::AppHandle, state: State<'_, AppState>, root: String) -> AppResult<RepoStatus> {
    network(app, state, root, |h, ctl| {
        h.repo.fetch_with(ctl)?;
        Ok(())
    })
    .await
}

/// Background fetch for the auto-fetch timer. Unlike `fetch_remote` it never opens the credential prompt
/// (a dialog appearing out of nowhere is worse than a skipped fetch), gives up on a stalled connection, and
/// does not take the repository's operation lock, so it never holds up what the user is doing. Like lazygit it
/// passes `--no-write-fetch-head` (so a concurrent pull doesn't collide on `FETCH_HEAD`) and doesn't prune.
#[tauri::command]
pub async fn auto_fetch(state: State<'_, AppState>, root: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    blocking(move || {
        handle
            .repo
            .git()
            .write_env(handle.repo.root(), QUIET_FETCH_ARGS, QUIET_FETCH_ENV)?;
        handle.repo.status()
    })
    .await
}

/// `auto_fetch` for a tab that is not on screen. It reads no status and leaves successful runs out of the
/// command log, which would otherwise fill up with other repositories' fetches.
#[tauri::command]
pub async fn fetch_in_background(state: State<'_, AppState>, root: String) -> AppResult<()> {
    let handle = state.get(&root)?;
    blocking(move || {
        handle
            .repo
            .git()
            .write_env_unlogged(handle.repo.root(), QUIET_FETCH_ARGS, QUIET_FETCH_ENV)?;
        Ok(())
    })
    .await
}

const QUIET_FETCH_ARGS: [&str; 3] = ["fetch", "--all", "--no-write-fetch-head"];
const QUIET_FETCH_ENV: &[(&str, &str)] = &[
    ("GCM_INTERACTIVE", "never"),
    ("GIT_HTTP_LOW_SPEED_LIMIT", "1000"),
    ("GIT_HTTP_LOW_SPEED_TIME", "20"),
];

#[tauri::command]
pub async fn pull_remote(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    root: String,
    strategy: Option<String>,
) -> AppResult<RepoStatus> {
    network(app, state, root, move |h, ctl| {
        h.repo.pull_using(strategy.as_deref(), ctl)?;
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn push_remote(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    root: String,
    force: bool,
) -> AppResult<RepoStatus> {
    network(app, state, root, move |h, ctl| h.repo.push_with(force, ctl)).await
}

/// A command line typed into the command log, run with Git's bash in the repository folder.
/// Deliberately a generic shell: it is the user typing, not the webview acting on its own.
#[tauri::command]
pub async fn run_shell(state: State<'_, AppState>, root: String, line: String) -> AppResult<CommandResult> {
    if line.trim().is_empty() {
        return Err(AppError::InvalidArgument("empty command".into()));
    }
    let handle = state.get(&root)?;
    let ctl = OpControl::new(state.begin_op(&root), |_| {});
    let argv = vec![line.clone()];
    let result = mutate(handle, move |h| {
        let out = h
            .repo
            .git()
            .run_shell(h.repo.root(), &line, gt_git::shell::SHELL_TIMEOUT, &ctl)?;
        Ok(CommandResult {
            argv,
            code: out.code,
            stdout: out.stdout_str(),
            stderr: out.stderr,
        })
    })
    .await;
    state.end_op(&root);
    result
}

/// Ask the running network operation for `root` to stop. Does not wait for it.
#[tauri::command]
pub fn cancel_op(state: State<'_, AppState>, root: String) {
    state.cancel_op(&root);
}

/// The user's answer to an `auth://prompt` event; `None` cancels the prompt.
#[tauri::command]
pub fn auth_answer(state: State<'_, AppState>, id: u32, value: Option<String>) {
    state.answer_prompt(id, value);
}

// ---- inspecting ----

/// Blame of `path` as of `rev` (the working tree when `None`).
#[tauri::command]
pub async fn blame_file(
    state: State<'_, AppState>,
    root: String,
    path: String,
    rev: Option<String>,
) -> AppResult<Vec<BlameLine>> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.blame(&path, rev.as_deref())).await
}

#[tauri::command]
pub async fn compare_refs(state: State<'_, AppState>, root: String, from: String, to: String) -> AppResult<Comparison> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.compare(&from, &to)).await
}

/// Launch the configured difftool on one file; it runs independently of the app.
#[tauri::command]
pub async fn open_difftool(state: State<'_, AppState>, root: String, spec: DiffSpec) -> AppResult<()> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.difftool(&spec)).await
}

// ---- bisect ----

#[tauri::command]
pub async fn bisect_state(state: State<'_, AppState>, root: String) -> AppResult<BisectState> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.bisect_state()).await
}

#[tauri::command]
pub async fn bisect_start(
    state: State<'_, AppState>,
    root: String,
    bad: String,
    good: String,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.bisect_start(&bad, &good)?;
        h.repo.status()
    })
    .await
}

/// `verdict`: `good`, `bad` or `skip`.
#[tauri::command]
pub async fn bisect_mark(
    state: State<'_, AppState>,
    root: String,
    verdict: String,
    rev: Option<String>,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.bisect_mark(&verdict, rev.as_deref())?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn bisect_reset(state: State<'_, AppState>, root: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.bisect_reset()?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn list_submodules(state: State<'_, AppState>, root: String) -> AppResult<Vec<Submodule>> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.submodules()).await
}

#[tauri::command]
pub async fn add_submodule(
    state: State<'_, AppState>,
    root: String,
    url: String,
    path: String,
    branch: Option<String>,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.add_submodule(&url, &path, branch.as_deref())?;
        h.repo.status()
    })
    .await
}

/// Init and check out submodules (all, or just `path`); `remote` moves them to their tracked branch tip.
#[tauri::command]
pub async fn update_submodules(
    state: State<'_, AppState>,
    root: String,
    path: Option<String>,
    remote: bool,
) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.update_submodules(path.as_deref(), remote)?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn sync_submodules(state: State<'_, AppState>, root: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.sync_submodules()?;
        h.repo.status()
    })
    .await
}

#[tauri::command]
pub async fn remove_submodule(state: State<'_, AppState>, root: String, path: String) -> AppResult<RepoStatus> {
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.remove_submodule(&path)?;
        h.repo.status()
    })
    .await
}

/// The local branches stacked below the current one, oldest first.
#[tauri::command]
pub async fn list_stack(state: State<'_, AppState>, root: String) -> AppResult<Vec<StackBranch>> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.stack()).await
}

/// Push the current branch and every stacked branch that differs from its upstream.
#[tauri::command]
pub async fn push_stack(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    root: String,
    force: bool,
) -> AppResult<RepoStatus> {
    network(app, state, root, move |h, ctl| {
        h.repo.push_stack(force, ctl).map(|_| ())
    })
    .await
}

// ---- Phase 4: integrations ----

/// All settings files live in the portable data folder next to the executable (see `portable`).
fn data_dir(app: &tauri::AppHandle) -> PathBuf {
    app.state::<AppState>().data_dir.clone()
}

/// `commands.json` for the user and the per-repository trust list.
fn config_files(app: &tauri::AppHandle) -> AppResult<(PathBuf, PathBuf)> {
    let dir = data_dir(app);
    Ok((dir.join("commands.json"), dir.join("trusted-repos.json")))
}

/// Layered settings files (see `gt_git::config_layers`) for the open repository, or just the user's file.
#[tauri::command]
pub async fn config_layers(
    app: tauri::AppHandle,
    root: Option<String>,
) -> AppResult<gt_git::config_layers::ConfigLayers> {
    let dir = data_dir(&app);
    blocking(move || {
        Ok(gt_git::config_layers::load(
            &dir.join("lazier-git.toml"),
            root.as_deref().map(std::path::Path::new),
        ))
    })
    .await
}

fn config_scope(scope: &str) -> AppResult<gt_git::config_layers::Scope> {
    gt_git::config_layers::Scope::parse(scope)
        .ok_or_else(|| AppError::InvalidArgument(format!("unknown config scope: {scope}")))
}

/// Write settings to the user's or the repository's config file. Returns the file written.
#[tauri::command]
pub async fn save_config_layer(
    app: tauri::AppHandle,
    scope: String,
    root: Option<String>,
    values: serde_json::Map<String, serde_json::Value>,
) -> AppResult<String> {
    let scope = config_scope(&scope)?;
    let dir = data_dir(&app);
    blocking(move || {
        gt_git::config_layers::save(
            &dir.join("lazier-git.toml"),
            root.as_deref().map(std::path::Path::new),
            scope,
            &values,
        )
        .map(|p| p.display().to_string())
        .map_err(AppError::InvalidArgument)
    })
    .await
}

#[tauri::command]
pub async fn remove_config_layer(app: tauri::AppHandle, scope: String, root: Option<String>) -> AppResult<()> {
    let scope = config_scope(&scope)?;
    let dir = data_dir(&app);
    blocking(move || {
        gt_git::config_layers::remove(
            &dir.join("lazier-git.toml"),
            root.as_deref().map(std::path::Path::new),
            scope,
        )
        .map_err(AppError::InvalidArgument)
    })
    .await
}

#[tauri::command]
pub async fn hosting_info(state: State<'_, AppState>, root: String, branch: Option<String>) -> AppResult<HostingInfo> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.hosting_info(branch.as_deref())).await
}

/// Open a hosting-provider page in the browser. The URL is built here from the repository's own
/// remote; the webview never supplies one.
#[tauri::command]
pub async fn open_hosting_link(
    state: State<'_, AppState>,
    root: String,
    kind: String,
    branch: Option<String>,
    oid: Option<String>,
) -> AppResult<String> {
    let handle = state.get(&root)?;
    blocking(move || {
        let info = handle.repo.hosting_info(branch.as_deref())?;
        let url = match kind.as_str() {
            "repo" => info.repo_url,
            "prs" => info.prs_url,
            "create_pr" => info
                .pr_create_url
                .ok_or_else(|| AppError::InvalidArgument("pick a branch first".into()))?,
            "branch" => info
                .branch_url
                .ok_or_else(|| AppError::InvalidArgument("pick a branch first".into()))?,
            "commit" => {
                let oid = oid.ok_or_else(|| AppError::InvalidArgument("missing commit".into()))?;
                if oid.len() < 7 || !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(AppError::InvalidArgument("invalid commit id".into()));
                }
                gt_git::hosting::commit_url(&info, &oid)
            }
            other => return Err(AppError::InvalidArgument(format!("unknown link kind: {other}"))),
        };
        gt_git::hosting::open_url(&url)?;
        Ok(url)
    })
    .await
}

/// Pull requests for a branch from the optional `gh`/`az` CLI; `None` when it is missing or not logged in.
#[tauri::command]
pub async fn pr_state(state: State<'_, AppState>, root: String, branch: String) -> AppResult<Option<Vec<PrState>>> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.pr_state(&branch)).await
}

#[tauri::command]
pub async fn pr_cli_installed(state: State<'_, AppState>, root: String) -> AppResult<bool> {
    let handle = state.get(&root)?;
    blocking(move || Ok(handle.repo.pr_cli_installed())).await
}

#[tauri::command]
pub async fn list_pull_requests(state: State<'_, AppState>, root: String, filter: String) -> AppResult<PrInbox> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.pull_requests(&filter)).await
}

#[tauri::command]
pub async fn pull_request_details(
    state: State<'_, AppState>,
    root: String,
    filter: String,
    numbers: Vec<u32>,
) -> AppResult<Vec<PrDetails>> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.pull_request_details(&filter, &numbers)).await
}

/// The full description of one pull request.
#[tauri::command]
pub async fn pr_body(state: State<'_, AppState>, root: String, number: u32, url: String) -> AppResult<PrBody> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.pr_body(number, &url)).await
}

/// One image of an Azure DevOps pull request description, as a `data:` URL.
#[tauri::command]
pub async fn pr_image(state: State<'_, AppState>, root: String, url: String, image: String) -> AppResult<String> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.pr_image(&url, &image)).await
}

/// The background check behind the pull request badge.
#[tauri::command]
pub async fn pr_waiting(state: State<'_, AppState>, roots: Vec<String>) -> AppResult<PrWaitingReport> {
    // A tab closed since the request was made is simply skipped.
    let handles: Vec<_> = roots
        .into_iter()
        .filter_map(|r| state.get(&r).ok().map(|h| (r, h)))
        .collect();
    blocking(move || {
        let repos: Vec<_> = handles.iter().map(|(root, h)| (root.clone(), &h.repo)).collect();
        Ok(gt_git::pulls::pr_waiting(&repos))
    })
    .await
}

/// Fetch a pull request into a local branch, ready to check out or to give a worktree.
#[tauri::command]
pub async fn prepare_pr_branch(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    root: String,
    number: u32,
    url: String,
    head: String,
    fork: bool,
) -> AppResult<PrBranch> {
    network_value(app, state, root, move |h, ctl| {
        h.repo.prepare_pr_branch(number, &url, &head, fork, ctl)
    })
    .await
}

/// Open a pull request page; only one belonging to a remote of this repository.
#[tauri::command]
pub async fn open_pull_request(state: State<'_, AppState>, root: String, url: String) -> AppResult<()> {
    let handle = state.get(&root)?;
    blocking(move || {
        handle.repo.pr_remote(&url)?;
        gt_git::hosting::open_url(&url)
    })
    .await
}

#[tauri::command]
pub async fn list_editors() -> Vec<EditorPreset> {
    tauri::async_runtime::spawn_blocking(gt_git::editors::presets)
        .await
        .unwrap_or_default()
}

#[tauri::command]
pub async fn open_in_editor(
    state: State<'_, AppState>,
    root: String,
    preset: String,
    path: String,
    line: Option<u32>,
) -> AppResult<()> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.open_in_editor(&preset, &path, line)).await
}

/// Experimental: the AI provider CLIs this app knows how to drive, and whether each is installed.
#[tauri::command]
pub async fn list_ai_providers() -> Vec<AiProvider> {
    tauri::async_runtime::spawn_blocking(gt_git::ai::providers)
        .await
        .unwrap_or_default()
}

/// Experimental: draft a commit message for the staged changes with the named provider's CLI.
#[tauri::command]
pub async fn suggest_commit_message(
    state: State<'_, AppState>,
    root: String,
    provider: String,
) -> AppResult<CommitSuggestion> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.suggest_commit_message(&provider)).await
}

#[tauri::command]
pub async fn blob_diff(state: State<'_, AppState>, root: String, spec: DiffSpec) -> AppResult<BlobDiff> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.blob_diff(&spec)).await
}

#[tauri::command]
pub async fn list_custom_commands(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    root: String,
) -> AppResult<CommandSet> {
    let (user, trust) = config_files(&app)?;
    let handle = state.get(&root)?;
    blocking(move || Ok(handle.repo.custom_commands(&user, &trust))).await
}

/// Where the user's own `commands.json` is read from.
#[tauri::command]
pub fn custom_commands_location(app: tauri::AppHandle) -> AppResult<String> {
    Ok(config_files(&app)?.0.display().to_string())
}

/// The repository's commands file as text, shown in the trust prompt.
#[tauri::command]
pub async fn repo_commands_source(state: State<'_, AppState>, root: String) -> AppResult<String> {
    let handle = state.get(&root)?;
    blocking(move || handle.repo.repo_commands_source()).await
}

#[tauri::command]
pub async fn trust_repo_commands(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    root: String,
    digest: String,
) -> AppResult<()> {
    let (_, trust) = config_files(&app)?;
    let handle = state.get(&root)?;
    blocking(move || handle.repo.trust_repo_commands(&trust, &digest)).await
}

#[tauri::command]
pub async fn revoke_repo_commands(app: tauri::AppHandle, state: State<'_, AppState>, root: String) -> AppResult<()> {
    let (_, trust) = config_files(&app)?;
    let handle = state.get(&root)?;
    blocking(move || handle.repo.revoke_repo_commands(&trust)).await
}

/// The command line a custom command would run, so the UI can show it before asking to run.
#[tauri::command]
pub async fn preview_custom_command(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    root: String,
    source: String,
    id: String,
    selection: Selection,
    answers: HashMap<String, String>,
) -> AppResult<Vec<String>> {
    let (user, trust) = config_files(&app)?;
    let handle = state.get(&root)?;
    blocking(move || {
        handle
            .repo
            .resolve_custom(&user, &trust, &source, &id, &selection, &answers)
            .map(|(_, argv)| argv)
    })
    .await
}

/// The choices of a menu prompt whose options come from a command.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn custom_menu_options(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    root: String,
    source: String,
    id: String,
    prompt: String,
    selection: Selection,
    answers: HashMap<String, String>,
) -> AppResult<Vec<String>> {
    let (user, trust) = config_files(&app)?;
    let handle = state.get(&root)?;
    blocking(move || {
        handle
            .repo
            .menu_options(&user, &trust, &source, &id, &prompt, &selection, &answers)
    })
    .await
}

#[tauri::command]
pub async fn run_custom_command(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    root: String,
    source: String,
    id: String,
    selection: Selection,
    answers: HashMap<String, String>,
) -> AppResult<CommandResult> {
    let (user, trust) = config_files(&app)?;
    let handle = state.get(&root)?;
    mutate(handle, move |h| {
        h.repo.run_custom(&user, &trust, &source, &id, &selection, &answers)
    })
    .await
}

#[tauri::command]
pub async fn check_update(app: tauri::AppHandle) -> AppResult<UpdateInfo> {
    let current = app.package_info().version.to_string();
    blocking(move || crate::update::check(&current)).await
}

/// Replace the executable with the release the user agreed to, then start it and exit this one.
#[tauri::command]
pub async fn install_update(app: tauri::AppHandle, version: String) -> AppResult<()> {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Err(AppError::InvalidArgument("an update is already being installed".into()));
    }
    let current = app.package_info().version.to_string();
    let dir = data_dir(&app);
    let data = dir.clone();
    let result = blocking(move || {
        // Read before the swap, which renames the running file out of the way.
        let exe = std::env::current_exe().map_err(|e| AppError::Unknown(format!("cannot locate the app: {e}")))?;
        crate::update::install(&current, &version, &data, &exe)?;
        Ok(exe)
    })
    .await;
    RUNNING.store(false, Ordering::SeqCst);
    let exe = result?;
    crate::portable::save_main_window(&app, &dir);
    std::process::Command::new(exe)
        .spawn()
        .map_err(|e| AppError::Unknown(format!("updated, but could not restart ({e}). Start the app again.")))?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub async fn open_releases_page() -> AppResult<()> {
    gt_git::hosting::open_url(&format!(
        "https://github.com/{}/releases/latest",
        gt_core::brand::RELEASE_REPO
    ))
}
