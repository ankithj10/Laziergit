// Typed IPC layer. Types come from Rust (ts-rs) in ./bindings; nothing else talks to Tauri directly.
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
/** What a stash takes: everything incl. untracked, tracked files only, staged changes only, or all but leave the index. */
export type StashScope = 'all' | 'tracked' | 'staged' | 'keep-index';
/** How `git pull` reconciles diverged branches when the configured default cannot. */
export type PullStrategy = 'ff-only' | 'rebase' | 'merge';
export interface ConfigLayers {
  values: Record<string, unknown>;
  sources: string[];
  errors: string[];
}
import type { AppError } from './bindings/AppError';
import type { AuthPrompt } from './bindings/AuthPrompt';
import type { BranchEntry } from './bindings/BranchEntry';
import type { CommandRecord } from './bindings/CommandRecord';
import type { CommitEntry } from './bindings/CommitEntry';
import type { CommitFile } from './bindings/CommitFile';
import type { ConflictFile } from './bindings/ConflictFile';
import type { Resolution } from './bindings/Resolution';
import type { DiffOptions } from './bindings/DiffOptions';
import type { DiffSpec } from './bindings/DiffSpec';
import type { FileDiff } from './bindings/FileDiff';
import type { HunkSelection } from './bindings/HunkSelection';
import type { OpProgress } from './bindings/OpProgress';
import type { OrphanBranch } from './bindings/OrphanBranch';
import type { RepoChanged } from './bindings/RepoChanged';
import type { ChangeScope } from './bindings/ChangeScope';
import type { ReflogEntry } from './bindings/ReflogEntry';
import type { RemoteEntry } from './bindings/RemoteEntry';
import type { RemoteTag } from './bindings/RemoteTag';
import type { RepoStatus } from './bindings/RepoStatus';
import type { UndoState } from './bindings/UndoState';
import type { Worktree } from './bindings/Worktree';
import type { StackBranch } from './bindings/StackBranch';
import type { Submodule } from './bindings/Submodule';
import type { StashEntry } from './bindings/StashEntry';
import type { TagEntry } from './bindings/TagEntry';
import type { BisectMark } from './bindings/BisectMark';
import type { BisectState } from './bindings/BisectState';
import type { BlameLine } from './bindings/BlameLine';
import type { Comparison } from './bindings/Comparison';
import type { TodoAction } from './bindings/TodoAction';
import type { TodoItem } from './bindings/TodoItem';
import type { BlobDiff } from './bindings/BlobDiff';
import type { CommandResult } from './bindings/CommandResult';
import type { CommandSet } from './bindings/CommandSet';
import type { AiProvider } from './bindings/AiProvider';
import type { CommitSuggestion } from './bindings/CommitSuggestion';
import type { EditorPreset } from './bindings/EditorPreset';
import type { HostingInfo } from './bindings/HostingInfo';
import type { PrState } from './bindings/PrState';
import type { PrBody } from './bindings/PrBody';
import type { PrDetails } from './bindings/PrDetails';
import type { PrInbox } from './bindings/PrInbox';
import type { PrWaitingReport } from './bindings/PrWaitingReport';
import type { PrBranch } from './bindings/PrBranch';
import type { Selection } from './bindings/Selection';
import type { UpdateInfo } from './bindings/UpdateInfo';

export type { AiProvider, CommitSuggestion, BlobDiff, CommandResult, CommandSet, EditorPreset, HostingInfo, PrBranch, PrInbox, PrState, Selection, UpdateInfo };
export type { CustomCommand } from './bindings/CustomCommand';
export type { CommandPrompt } from './bindings/CommandPrompt';
export type { CommandContext } from './bindings/CommandContext';
export type { Submodule, StackBranch, Worktree, BisectMark, BisectState, BlameLine, Comparison, ConflictFile, Resolution, ReflogEntry, RemoteEntry, RemoteTag, TodoAction, TodoItem, UndoState };
export interface RepoMeta {
  git_version: string;
}
export type HistoryAction = 'drop' | 'squash' | 'fixup' | 'reword' | 'edit' | 'move_up' | 'move_down';
export type { ConflictSegment } from './bindings/ConflictSegment';
export type { AppError, AuthPrompt, BranchEntry, OrphanBranch, ChangeScope, CommandRecord, CommitEntry, CommitFile, DiffOptions, DiffSpec, FileDiff, HunkSelection, OpProgress, RepoChanged, RepoStatus, StashEntry, TagEntry };
export type { DiffLine } from './bindings/DiffLine';
export type { Hunk } from './bindings/Hunk';
export type { StatusEntry } from './bindings/StatusEntry';
export type { ChangeKind } from './bindings/ChangeKind';

export function errorMessage(e: unknown): string {
  if (e && typeof e === 'object' && 'kind' in e) {
    const err = e as AppError;
    return 'detail' in err ? `${err.kind}: ${typeof err.detail === 'string' ? err.detail : JSON.stringify(err.detail)}` : err.kind;
  }
  return String(e);
}

export const ipc = {
  openRepo: (path: string) => invoke<RepoStatus>('open_repo', { path }),
  initRepo: (path: string) => invoke<RepoStatus>('init_repo', { path }),
  closeRepo: (root: string) => invoke<void>('close_repo', { root }),
  /** Hidden or minimized: let the webview trim its memory. Shown again: back to normal. */
  setLowMemory: (low: boolean) => invoke<void>('set_low_memory', { low }),
  getStatus: (root: string) => invoke<RepoStatus>('get_status', { root }),
  stage: (root: string, paths: string[]) => invoke<RepoStatus>('stage_paths', { root, paths }),
  unstage: (root: string, paths: string[]) => invoke<RepoStatus>('unstage_paths', { root, paths }),
  discard: (root: string, paths: string[]) => invoke<RepoStatus>('discard_paths', { root, paths }),
  commit: (root: string, summary: string, description: string, noVerify: boolean) =>
    invoke<RepoStatus>('create_commit', { root, summary, description, noVerify }),
  amend: (root: string, summary: string, description: string, noVerify: boolean) =>
    invoke<RepoStatus>('amend_commit', { root, summary, description, noVerify }),
  diff: (root: string, spec: DiffSpec, opts: DiffOptions) => invoke<FileDiff>('get_diff', { root, spec, opts }),
  branches: (root: string) => invoke<BranchEntry[]>('list_branches', { root }),
  checkout: (root: string, name: string, remote: boolean, autostash: boolean) =>
    invoke<RepoStatus>('checkout_branch', { root, name, remote, autostash }),
  createBranch: (root: string, name: string, start: string | null, checkout: boolean) =>
    invoke<RepoStatus>('create_branch', { root, name, start, checkout }),
  deleteBranch: (root: string, name: string, force: boolean) => invoke<RepoStatus>('delete_branch', { root, name, force }),
  orphanBranches: (root: string) => invoke<OrphanBranch[]>('list_orphan_branches', { root }),
  deleteBranches: (root: string, names: string[]) => invoke<RepoStatus>('delete_branches', { root, names }),
  renameBranch: (root: string, old: string, newName: string) => invoke<RepoStatus>('rename_branch', { root, old, new: newName }),
  previousBranch: (root: string) => invoke<string | null>('previous_branch', { root }),
  setUpstream: (root: string, branch: string, upstream: string | null) =>
    invoke<RepoStatus>('set_branch_upstream', { root, branch, upstream }),
  deleteRemoteBranch: (root: string, name: string) => invoke<RepoStatus>('delete_remote_branch', { root, name }),
  addIgnore: (root: string, paths: string[], local: boolean) => invoke<RepoStatus>('add_ignore', { root, paths, local }),
  applySelection: (root: string, path: string, selection: HunkSelection[], stage: boolean, context: number) =>
    invoke<RepoStatus>('apply_selection', { root, path, selection, stage, context }),
  rebase: (root: string, onto: string) => invoke<RepoStatus>('rebase_onto', { root, onto }),
  rebaseAction: (root: string, action: 'continue' | 'skip' | 'abort') => invoke<RepoStatus>('rebase_action', { root, action }),
  commitMessage: (root: string, oid: string) => invoke<string>('commit_message', { root, oid }),
  rebasePlan: (root: string, oid: string) => invoke<TodoItem[]>('rebase_plan', { root, oid }),
  rebaseInteractive: (root: string, start: string, items: TodoItem[]) =>
    invoke<RepoStatus>('rebase_interactive', { root, start, items }),
  rebasePlanOnto: (root: string, onto: string) => invoke<TodoItem[]>('rebase_plan_onto', { root, onto }),
  rebaseInteractiveOnto: (root: string, onto: string, items: TodoItem[]) =>
    invoke<RepoStatus>('rebase_interactive_onto', { root, onto, items }),
  editCommit: (root: string, oid: string, action: HistoryAction, message: string | null = null) =>
    invoke<RepoStatus>('edit_commit', { root, oid, action, message }),
  createFixup: (root: string, oid: string, kind: 'fixup' | 'amend') => invoke<RepoStatus>('create_fixup', { root, oid, kind }),
  autosquash: (root: string, oid: string) => invoke<RepoStatus>('autosquash', { root, oid }),
  amendOld: (root: string, oid: string) => invoke<RepoStatus>('amend_old_commit', { root, oid }),
  rebaseOntoBase: (root: string, onto: string, base: string) => invoke<RepoStatus>('rebase_onto_base', { root, onto, base }),
  moveToBranch: (root: string, oid: string, name: string) => invoke<RepoStatus>('move_commits_to_branch', { root, oid, name }),
  submodules: (root: string) => invoke<Submodule[]>('list_submodules', { root }),
  addSubmodule: (root: string, url: string, path: string, branch: string | null) =>
    invoke<RepoStatus>('add_submodule', { root, url, path, branch }),
  updateSubmodules: (root: string, path: string | null, remote: boolean) =>
    invoke<RepoStatus>('update_submodules', { root, path, remote }),
  syncSubmodules: (root: string) => invoke<RepoStatus>('sync_submodules', { root }),
  removeSubmodule: (root: string, path: string) => invoke<RepoStatus>('remove_submodule', { root, path }),
  stack: (root: string) => invoke<StackBranch[]>('list_stack', { root }),
  pushStack: (root: string, force: boolean) => invoke<RepoStatus>('push_stack', { root, force }),
  findFixupBase: (root: string) => invoke<string>('find_fixup_base', { root }),
  setAuthor: (root: string, oid: string, author: string | null) => invoke<RepoStatus>('set_commit_author', { root, oid, author }),
  addCoAuthor: (root: string, oid: string, who: string) => invoke<RepoStatus>('add_co_author', { root, oid, who }),
  removeFromCommit: (root: string, oid: string, path: string, selection: HunkSelection[], context: number) =>
    invoke<RepoStatus>('remove_from_commit', { root, oid, path, selection, context }),
  movePatch: (root: string, oid: string, path: string, selection: HunkSelection[], context: number, newMessage: string | null) =>
    invoke<RepoStatus>('move_patch', { root, oid, path, selection, context, newMessage }),
  worktrees: (root: string) => invoke<Worktree[]>('list_worktrees', { root }),
  addWorktree: (root: string, path: string, start: string | null, newBranch: string | null) =>
    invoke<RepoStatus>('add_worktree', { root, path, start, newBranch }),
  removeWorktree: (root: string, path: string, force: boolean) => invoke<RepoStatus>('remove_worktree', { root, path, force }),
  blame: (root: string, path: string, rev: string | null) => invoke<BlameLine[]>('blame_file', { root, path, rev }),
  compare: (root: string, from: string, to: string) => invoke<Comparison>('compare_refs', { root, from, to }),
  difftool: (root: string, spec: DiffSpec) => invoke<void>('open_difftool', { root, spec }),
  bisectState: (root: string) => invoke<BisectState>('bisect_state', { root }),
  bisectStart: (root: string, bad: string, good: string) => invoke<RepoStatus>('bisect_start', { root, bad, good }),
  bisectMark: (root: string, verdict: 'good' | 'bad' | 'skip', rev: string | null = null) =>
    invoke<RepoStatus>('bisect_mark', { root, verdict, rev }),
  bisectReset: (root: string) => invoke<RepoStatus>('bisect_reset', { root }),
  cherryPick: (root: string, oids: string[]) => invoke<RepoStatus>('cherry_pick', { root, oids }),
  revert: (root: string, oids: string[]) => invoke<RepoStatus>('revert_commits', { root, oids }),
  remotes: (root: string) => invoke<RemoteEntry[]>('list_remotes', { root }),
  addRemote: (root: string, name: string, url: string) => invoke<RepoStatus>('add_remote', { root, name, url }),
  removeRemote: (root: string, name: string) => invoke<RepoStatus>('remove_remote', { root, name }),
  renameRemote: (root: string, old: string, newName: string) => invoke<RepoStatus>('rename_remote', { root, old, new: newName }),
  setRemoteUrl: (root: string, name: string, url: string) => invoke<RepoStatus>('set_remote_url', { root, name, url }),
  fetchOne: (root: string, name: string) => invoke<RepoStatus>('fetch_one_remote', { root, name }),
  remoteTags: (root: string, remote: string) => invoke<RemoteTag[]>('list_remote_tags', { root, remote }),
  pushTag: (root: string, remote: string, tag: string) => invoke<RepoStatus>('push_tag', { root, remote, tag }),
  deleteRemoteTag: (root: string, remote: string, tag: string) =>
    invoke<RepoStatus>('delete_remote_tag', { root, remote, tag }),
  reflog: (root: string, limit: number) => invoke<ReflogEntry[]>('get_reflog', { root, limit }),
  /** Quiet background fetch (no credential prompt); resolves with fresh status. */
  autoFetch: (root: string) => invoke<RepoStatus>('auto_fetch', { root }),
  /** The same fetch for a tab that is not on screen: no status, and only a failure reaches the command log. */
  fetchInBackground: (root: string) => invoke<void>('fetch_in_background', { root }),
  undoState: (root: string) => invoke<UndoState>('undo_state', { root }),
  /** Git version in use and the time of the last fetch (seconds since the epoch), for the status bar. */
  repoMeta: (root: string) => invoke<RepoMeta>('repo_meta', { root }),
  undo: (root: string) => invoke<RepoStatus>('undo', { root }),
  redo: (root: string) => invoke<RepoStatus>('redo', { root }),
  conflict: (root: string, path: string) => invoke<ConflictFile>('get_conflict', { root, path }),
  resolveConflict: (root: string, path: string, choices: Resolution[]) =>
    invoke<RepoStatus>('resolve_conflict', { root, path, choices }),
  resolveConflictSide: (root: string, path: string, side: 'ours' | 'theirs') =>
    invoke<RepoStatus>('resolve_conflict_side', { root, path, side }),
  resolveDeleted: (root: string, path: string, keep: boolean) =>
    invoke<RepoStatus>('resolve_deleted', { root, path, keep }),
  stashes: (root: string) => invoke<StashEntry[]>('list_stashes', { root }),
  tags: (root: string) => invoke<TagEntry[]>('list_tags', { root }),
  stashPush: (root: string, message: string, includeUntracked: boolean) =>
    invoke<RepoStatus>('stash_push', { root, message, includeUntracked }),
  stashAction: (root: string, index: number, action: 'apply' | 'pop' | 'drop') =>
    invoke<RepoStatus>('stash_action', { root, index, action }),
  stashPushScoped: (root: string, message: string, scope: StashScope, paths: string[]) =>
    invoke<RepoStatus>('stash_push_scoped', { root, message, scope, paths }),
  stashRename: (root: string, index: number, message: string) => invoke<RepoStatus>('stash_rename', { root, index, message }),
  stashBranch: (root: string, index: number, name: string) => invoke<RepoStatus>('stash_branch', { root, index, name }),
  createTag: (root: string, name: string, target: string | null, message: string) =>
    invoke<RepoStatus>('create_tag', { root, name, target, message }),
  deleteTag: (root: string, name: string) => invoke<RepoStatus>('delete_tag', { root, name }),
  merge: (root: string, branch: string, mode: 'ff' | 'no-ff' | 'squash') =>
    invoke<RepoStatus>('merge_branch', { root, branch, mode }),
  abortMerge: (root: string) => invoke<RepoStatus>('abort_merge', { root }),
  reset: (root: string, target: string, mode: 'soft' | 'mixed' | 'hard') =>
    invoke<RepoStatus>('reset_to', { root, target, mode }),
  fetch: (root: string) => invoke<RepoStatus>('fetch_remote', { root }),
  pull: (root: string, strategy: PullStrategy | null = null) => invoke<RepoStatus>('pull_remote', { root, strategy }),
  push: (root: string, force: boolean) => invoke<RepoStatus>('push_remote', { root, force }),
  logPage: (root: string, skip: number, count: number, search: string | null, path: string | null = null, rev: string | null = null) =>
    invoke<CommitEntry[]>('log_page', { root, skip, count, search, path, rev }),
  nukeWorkingTree: (root: string) => invoke<RepoStatus>('nuke_working_tree', { root }),
  commitFiles: (root: string, oid: string) => invoke<CommitFile[]>('commit_files', { root, oid }),
  cancelOp: (root: string) => invoke<void>('cancel_op', { root }),
  hostingInfo: (root: string, branch: string | null) => invoke<HostingInfo>('hosting_info', { root, branch }),
  openHostingLink: (root: string, kind: 'repo' | 'prs' | 'create_pr' | 'branch' | 'commit', branch: string | null, oid: string | null = null) =>
    invoke<string>('open_hosting_link', { root, kind, branch, oid }),
  prState: (root: string, branch: string) => invoke<PrState[] | null>('pr_state', { root, branch }),
  prCliInstalled: (root: string) => invoke<boolean>('pr_cli_installed', { root }),
  listPullRequests: (root: string, filter: 'open' | 'merged' | 'closed') => invoke<PrInbox>('list_pull_requests', { root, filter }),
  pullRequestDetails: (root: string, filter: 'open' | 'merged' | 'closed', numbers: number[]) => invoke<PrDetails[]>('pull_request_details', { root, filter, numbers }),
  prBody: (root: string, number: number, url: string) => invoke<PrBody>('pr_body', { root, number, url }),
  prImage: (root: string, url: string, image: string) => invoke<string>('pr_image', { root, url, image }),
  prWaiting: (roots: string[]) => invoke<PrWaitingReport>('pr_waiting', { roots }),
  preparePrBranch: (root: string, number: number, url: string, head: string, fork: boolean) =>
    invoke<PrBranch>('prepare_pr_branch', { root, number, url, head, fork }),
  openPullRequest: (root: string, url: string) => invoke<void>('open_pull_request', { root, url }),
  editors: () => invoke<EditorPreset[]>('list_editors'),
  aiProviders: () => invoke<AiProvider[]>('list_ai_providers'),
  suggestCommitMessage: (root: string, provider: string) => invoke<CommitSuggestion>('suggest_commit_message', { root, provider }),
  checkUpdate: () => invoke<UpdateInfo>('check_update'),
  /** Resolves just before the app exits and the new version starts. */
  installUpdate: (version: string) => invoke<void>('install_update', { version }),
  openReleasesPage: () => invoke<void>('open_releases_page'),
  openInEditor: (root: string, preset: string, path: string, line: number | null) => invoke<void>('open_in_editor', { root, preset, path, line }),
  blobDiff: (root: string, spec: DiffSpec) => invoke<BlobDiff>('blob_diff', { root, spec }),
  customCommands: (root: string) => invoke<CommandSet>('list_custom_commands', { root }),
  configLayers: (root: string | null) => invoke<ConfigLayers>('config_layers', { root }),
  saveConfigLayer: (scope: 'user' | 'repo', root: string | null, values: Record<string, unknown>) => invoke<string>('save_config_layer', { scope, root, values }),
  removeConfigLayer: (scope: 'user' | 'repo', root: string | null) => invoke<void>('remove_config_layer', { scope, root }),
  customCommandsLocation: () => invoke<string>('custom_commands_location'),
  repoCommandsSource: (root: string) => invoke<string>('repo_commands_source', { root }),
  trustRepoCommands: (root: string, digest: string) => invoke<void>('trust_repo_commands', { root, digest }),
  revokeRepoCommands: (root: string) => invoke<void>('revoke_repo_commands', { root }),
  previewCustomCommand: (root: string, source: string, id: string, selection: Selection, answers: Record<string, string>) =>
    invoke<string[]>('preview_custom_command', { root, source, id, selection, answers }),
  customMenuOptions: (root: string, source: string, id: string, prompt: string, selection: Selection, answers: Record<string, string>) =>
    invoke<string[]>('custom_menu_options', { root, source, id, prompt, selection, answers }),
  runCustomCommand: (root: string, source: string, id: string, selection: Selection, answers: Record<string, string>) =>
    invoke<CommandResult>('run_custom_command', { root, source, id, selection, answers }),
  authAnswer: (id: number, value: string | null) => invoke<void>('auth_answer', { id, value }),
  commandLog: () => invoke<CommandRecord[]>('command_log'),
  runShell: (root: string, line: string) => invoke<CommandResult>('run_shell', { root, line }),
  onRepoChanged: (cb: (e: RepoChanged) => void): Promise<UnlistenFn> =>
    listen<RepoChanged>('repo://changed', (ev) => cb(ev.payload)),
  onProgress: (cb: (e: OpProgress) => void): Promise<UnlistenFn> =>
    listen<OpProgress>('op://progress', (ev) => cb(ev.payload)),
  onAuthPrompt: (cb: (e: AuthPrompt) => void): Promise<UnlistenFn> =>
    listen<AuthPrompt>('auth://prompt', (ev) => cb(ev.payload)),
  pickFolder: async (): Promise<string | null> => {
    const sel = await open({ directory: true, multiple: false });
    return typeof sel === 'string' ? sel : null;
  },
};
