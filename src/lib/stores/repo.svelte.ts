import { settings } from '../settings/settings.svelte';
import { sameJson } from '../equal';
import { historyCache } from './historyCache';
import { commitCache } from './commitCache';
import { t } from '../i18n';
import { confirmDialog } from './confirm.svelte';
import { layout } from './layout.svelte';
import { errorMessage, ipc, type PullStrategy, type StashScope, type ChangeScope, type BisectState, type Worktree, type StackBranch, type Submodule, type HistoryAction, type TodoItem, type BranchEntry, type Resolution, type RemoteEntry, type RemoteTag, type UndoState, type Comparison, type HunkSelection, type CommandRecord, type RepoStatus, type StashEntry, type TagEntry } from '../ipc';

const RECENT_KEY = 'lazier-git.recent';

function loadRecent(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]');
    return Array.isArray(v) ? v.filter((x) => typeof x === 'string').slice(0, 10) : [];
  } catch {
    return [];
  }
}

const SCOPE_KEY = 'lazier-git.historyScope';

function readScope(): 'all' | 'current' {
  try {
    return localStorage.getItem(SCOPE_KEY) === 'all' ? 'all' : 'current';
  } catch {
    return 'current';
  }
}

export function saveScope(scope: 'all' | 'current') {
  try {
    localStorage.setItem(SCOPE_KEY, scope);
  } catch {
    /* the scope is a convenience only */
  }
}

/** What a tab shows, kept while another tab is active so switching back paints at once. */
interface TabSnapshot {
  status: RepoStatus;
  branches: BranchEntry[];
  stashes: StashEntry[];
  tags: TagEntry[];
  remotes: RemoteEntry[];
  worktrees: Worktree[];
  stack: StackBranch[];
  submodules: Submodule[];
  undoState: UndoState;
  bisect: BisectState | null;
}

export interface SyncCounts {
  ahead: number;
  behind: number;
}

/** The checked-out branch or its tip changed, or an operation started or ended. */
function headMoved(prev: RepoStatus, next: RepoStatus): boolean {
  return prev.branch.oid !== next.branch.oid || prev.branch.head !== next.branch.head || prev.operation !== next.operation;
}

class RepoStore {
  status = $state.raw<RepoStatus | null>(null);
  error = $state<string | null>(null);
  /** Per-tab, so an operation running in one tab never shows (or blocks) another. Read through `busy`, `syncing`, `progress`. */
  private busyBy = $state<Record<string, boolean>>({});
  private syncingBy = $state<Record<string, 'fetch' | 'pull' | 'push'>>({});
  private progressBy = $state<Record<string, string>>({});
  recent = $state<string[]>(loadRecent());
  /** Roots of the open repositories, in tab order. The backend keeps one handle (and watcher) per tab. */
  tabs = $state<string[]>([]);
  commands = $state.raw<CommandRecord[]>([]);
  branches = $state.raw<BranchEntry[]>([]);
  stashes = $state.raw<StashEntry[]>([]);
  tags = $state.raw<TagEntry[]>([]);
  remotes = $state.raw<RemoteEntry[]>([]);
  worktrees = $state.raw<Worktree[]>([]);
  /** Local branches stacked below the current one, oldest first. */
  stack = $state.raw<StackBranch[]>([]);
  submodules = $state.raw<Submodule[]>([]);
  /** Bumped when history may have changed (commit, checkout, fetch...). */
  historyRev = $state(0);
  /** Bumped when a pull moves the checked-out branch, so History selects its new tip. */
  pulledRev = $state(0);
  /** Branch whose history the History view shows (viewed, not checked out); null shows every branch. */
  historyBranch = $state<string | null>(null);
  /** Which refs History lists when no single branch is picked: every branch, or just the checked-out one. */
  historyScope = $state<'all' | 'current'>(readScope());
  /** Bumped on every status refresh, so open diffs re-fetch. */
  statusRev = $state(0);
  /** True while the command log panel is on screen; otherwise the log is not fetched. */
  logWanted = false;
  diffContext = $state(settings.data.diffContext);
  diffIgnoreWs = $state(settings.data.diffIgnoreWhitespace);
  /** Compare mode: the dashboard panels show what differs between two refs (A = from, B = to). Null when off. */
  compare = $state<{ from: string; to: string } | null>(null);
  /** Result for `compare` (filled by the Compare panels), shared with the compare bar. */
  comparison = $state<Comparison | null>(null);
  compareError = $state<string | null>(null);
  /** The Time machine popover (the reflog) is open. */
  timeOpen = $state(false);
  /** What Undo/Redo would do right now (labels); refreshed after every operation. */
  undoState = $state<UndoState>({ undo: null, redo: null });
  toast = $state<string | null>(null);
  /** Set when the folder just opened is not a repository, so the UI can offer `git init`. */
  notARepo = $state<string | null>(null);
  /** Network operation in flight, and its latest progress line ("Receiving objects: 45%"). */
  get busy(): boolean {
    return !!this.root && !!this.busyBy[this.root];
  }
  get syncing(): 'fetch' | 'pull' | 'push' | null {
    return (this.root && this.syncingBy[this.root]) || null;
  }
  get progress(): string | null {
    return (this.root && this.progressBy[this.root]) || null;
  }
  private setBusy(root: string | null, on: boolean) {
    if (root === null) return;
    if (on) this.busyBy[root] = true;
    else delete this.busyBy[root];
  }
  private setSyncing(root: string, kind: 'fetch' | 'pull' | 'push' | null) {
    if (kind) this.syncingBy[root] = kind;
    else delete this.syncingBy[root];
    delete this.progressBy[root];
  }
  /** A progress line from a running network command of tab `root`. */
  setProgress(root: string, line: string) {
    if (this.syncingBy[root]) this.progressBy[root] = line;
  }
  /** Commits copied for cherry-pick, in the order they were added. */
  copied = $state<string[]>([]);
  /** The running bisect session, or null. */
  bisect = $state<BisectState | null>(null);
  /** Commit marked as the base for "rebase onto": the commits after it are the ones that move. */
  baseMark = $state<{ root: string; oid: string; subject: string } | null>(null);
  /** Bumped after each background fetch, so the status bar re-reads when the repository last fetched. */
  fetchRev = $state(0);
  /** Why a tab's last background fetch failed; no entry after a good one. */
  private fetchErrors = $state<Record<string, string>>({});
  /** Ahead/behind of the checked-out branch for tabs that are not on screen, shown on the tab. */
  private counts = $state<Record<string, SyncCounts>>({});
  private snapshots = new Map<string, TabSnapshot>();
  /** Background tabs whose cached lists are behind the repository; reloaded when the tab is shown again. */
  private outdated = new Set<string>();
  /** Bumped on every tab switch; a response that started before the latest switch is dropped. */
  private switchSeq = 0;
  /** Status of a repository that finished opening after the user had already moved on. */
  private stale: RepoStatus | null = null;
  private lastKind: string | null = null;
  private toastTimer: ReturnType<typeof setTimeout> | undefined;

  get root() {
    return this.status?.root ?? null;
  }

  /** Why the open tab's last background fetch failed (shown as a tooltip), or null. */
  get autoFetchError() {
    return (this.root && this.fetchErrors[this.root]) || null;
  }

  notify(msg: string) {
    this.toast = msg;
    clearTimeout(this.toastTimer);
    this.toastTimer = setTimeout(() => (this.toast = null), 1800);
  }

  private remember(root: string) {
    if (!this.tabs.includes(root)) this.tabs = [...this.tabs, root];
    this.recent = [root, ...this.recent.filter((r) => r !== root)].slice(0, 10);
    try {
      localStorage.setItem(RECENT_KEY, JSON.stringify(this.recent));
    } catch {
      /* storage unavailable: recents are a convenience only */
    }
  }

  /** Run an IPC call that returns fresh status; surface failures instead of throwing. */
  private async run(fn: () => Promise<RepoStatus>, guard?: number): Promise<boolean> {
    this.notARepo = null;
    const from = this.root;
    this.setBusy(from, true);
    try {
      const next = await fn();
      if (guard !== undefined && guard !== this.switchSeq) {
        this.stale = next;
        this.lastKind = null;
        return false;
      }
      // The user changed tabs while this ran: the result belongs to the tab they left.
      if (guard === undefined && this.root !== from) {
        this.outdated.add(next.root);
        this.setCounts(next.root, next.branch);
        return true;
      }
      const prev = this.status;
      // Another repository takes over the panels: bring its own cached lists (or none), never keep the previous ones.
      if (prev && prev.root !== next.root) {
        this.saveSnapshot();
        this.applyLists(this.snapshots.get(next.root));
      }
      this.status = next;
      this.error = null;
      this.statusRev++;
      if (prev?.root !== this.status.root || prev.branch.oid !== this.status.branch.oid) this.historyRev++;
      // Stack, submodules and the reflog-derived undo state are the costly probes; they only change
      // when the repo, the checked-out branch or its tip moved, or an operation started or ended.
      const moved = !prev || prev.root !== this.status.root || headMoved(prev, this.status);
      void this.refreshBranches();
      void this.refreshStashesAndTags(moved);
      if (moved) void this.refreshUndoState();
      void this.refreshBisect();
      return true;
    } catch (e) {
      this.lastKind = e && typeof e === 'object' && 'kind' in e ? String((e as { kind: unknown }).kind) : null;
      if (this.lastKind === 'Cancelled') {
        this.error = null;
        this.notify('Cancelled');
      } else {
        this.error = errorMessage(e);
        if (this.lastKind === 'Conflict') void this.syncStatusQuietly();
      }
      return false;
    } finally {
      this.setBusy(from, false);
      void this.refreshLog();
    }
  }

  async open(path: string, guard?: number) {
    guard ??= ++this.switchSeq;
    // A registered tab already has its backend handle: skip the `rev-parse --show-toplevel` of `open_repo`.
    const known = this.tabs.includes(path);
    if (await this.run(() => (known ? ipc.getStatus(path) : ipc.openRepo(path)), guard)) this.remember(this.status!.root);
    else if (this.stale) {
      this.remember(this.stale.root);
      this.setCounts(this.stale.root, this.stale.branch);
      this.stale = null;
    } else if (this.lastKind === 'NotARepo') this.notARepo = path;
  }

  /** Branch name (or short oid when detached) of an open tab; inactive tabs use their last snapshot. Empty when unknown. */
  branchOf(root: string): string {
    const b = (root === this.root ? this.status : this.snapshots.get(root)?.status)?.branch;
    return b ? (b.head ?? b.oid?.slice(0, 7) ?? '') : '';
  }

  /** Commits to push and pull on a tab's checked-out branch; zeros when unknown. */
  syncOf(root: string): SyncCounts {
    const c = root === this.root ? this.status?.branch : this.counts[root];
    return { ahead: c?.ahead ?? 0, behind: c?.behind ?? 0 };
  }

  private setCounts(root: string, { ahead, behind }: SyncCounts) {
    if (this.tabs.includes(root)) this.counts[root] = { ahead, behind };
  }

  /** Re-read a background tab's counts. Lists branches rather than running `status`, which scans the worktree. */
  async refreshCounts(root: string) {
    try {
      const current = (await ipc.branches(root)).find((b) => b.current);
      // The tab on screen reads its live status instead.
      if (root !== this.root) this.setCounts(root, current ?? { ahead: 0, behind: 0 });
    } catch {
      /* keep the last known counts */
    }
  }

  private saveSnapshot() {
    if (!this.status || !this.tabs.includes(this.status.root)) return;
    this.setCounts(this.status.root, this.status.branch);
    this.snapshots.set(this.status.root, {
      status: this.status,
      branches: this.branches,
      stashes: this.stashes,
      tags: this.tags,
      remotes: this.remotes,
      worktrees: this.worktrees,
      stack: this.stack,
      submodules: this.submodules,
      undoState: this.undoState,
      bisect: this.bisect,
    });
  }

  private applySnapshot(s: TabSnapshot) {
    this.status = s.status;
    this.applyLists(s);
  }

  private applyLists(s?: TabSnapshot) {
    this.branches = s?.branches ?? [];
    this.stashes = s?.stashes ?? [];
    this.tags = s?.tags ?? [];
    this.remotes = s?.remotes ?? [];
    this.worktrees = s?.worktrees ?? [];
    this.stack = s?.stack ?? [];
    this.submodules = s?.submodules ?? [];
    this.undoState = s?.undoState ?? { undo: null, redo: null };
    this.bisect = s?.bisect ?? null;
  }

  /** A repository that is not on screen changed: its cached lists need a reload. */
  markOutdated(root: string) {
    if (this.tabs.includes(root)) this.outdated.add(root);
  }

  /** Apply a load only if its tab is still on screen. An equal value is skipped so the panel does not re-render. */
  private async load<T>(root: string, pending: Promise<T>, current: () => T, apply: (v: T) => void) {
    const v = await pending;
    if (root !== this.root) this.outdated.add(root);
    else if (!sameJson(v, current())) apply(v);
  }

  /** What History shows of the branches: a change here means its rows are stale. */
  private branchSignature() {
    return JSON.stringify(this.branches.map((b) => [b.name, b.ahead, b.behind, b.subject]));
  }

  /** Reload a tab that changed in the background; History's cached rows are reloaded only if a branch moved. */
  private async reloadOutdated(root: string) {
    const before = this.branchSignature();
    void this.refreshStashesAndTags();
    void this.refreshUndoState();
    void this.refreshBisect();
    try {
      await this.refreshBranches();
    } catch {
      this.markOutdated(root);
      return;
    }
    if (root === this.root && this.branchSignature() !== before) this.historyRev++;
  }

  /** Check a cached tab against the repository: one `status`, and the full refresh only if HEAD or an operation moved. */
  private async revalidate(root: string, seq: number) {
    try {
      const next = await ipc.getStatus(root);
      if (seq !== this.switchSeq || root !== this.root) return;
      const prev = this.status!;
      if (headMoved(prev, next)) await this.run(() => Promise.resolve(next), seq);
      else if (!sameJson(next, prev)) {
        this.status = next;
        this.statusRev++;
      }
    } catch (e) {
      if (seq === this.switchSeq) this.error = errorMessage(e);
    }
  }

  /** Open several repositories as tabs and finish on the first one that opened. Returns the paths that failed. */
  async openAll(paths: string[]): Promise<string[]> {
    const failed: string[] = [];
    let first: string | null = null;
    for (const path of paths) {
      await this.open(path);
      this.notARepo = null;
      if (this.error) {
        failed.push(path);
      } else {
        first ??= this.root;
      }
      this.error = null;
    }
    if (first) await this.activate(first);
    if (failed.length) this.error = `Could not open: ${failed.join(', ')}`;
    return failed;
  }

  async activate(root: string) {
    if (root === this.root) return;
    const snap = this.tabs.includes(root) ? this.snapshots.get(root) : undefined;
    if (!snap) return this.open(root);
    // Show the cached tab immediately, then revalidate in the background.
    const seq = ++this.switchSeq;
    this.saveSnapshot();
    // Background fetches keep `counts` fresher than the snapshot's status: carry them over so the tab's
    // ahead/behind arrows do not flash back to old values until the revalidating status arrives.
    const c = this.counts[root];
    const b = snap.status.branch;
    this.applySnapshot(c && (c.ahead !== b.ahead || c.behind !== b.behind) ? { ...snap, status: { ...snap.status, branch: { ...b, ahead: c.ahead, behind: c.behind } } } : snap);
    this.error = null;
    this.notARepo = null;
    this.statusRev++;
    this.remember(root);
    if (this.outdated.delete(root)) void this.reloadOutdated(root);
    await this.revalidate(root, seq);
  }

  /** Put an open tab at position `to`. Ctrl+Tab and the repository menu follow the same order. */
  moveTab(root: string, to: number) {
    const from = this.tabs.indexOf(root);
    if (from < 0 || from === to) return;
    const next = this.tabs.filter((t) => t !== root);
    next.splice(to, 0, root);
    this.tabs = next;
  }

  async closeTab(root: string) {
    const i = this.tabs.indexOf(root);
    if (i < 0) return;
    this.tabs = this.tabs.filter((t) => t !== root);
    this.snapshots.delete(root);
    this.outdated.delete(root);
    delete this.fetchErrors[root];
    delete this.counts[root];
    delete this.busyBy[root];
    delete this.syncingBy[root];
    delete this.progressBy[root];
    historyCache.delete(root);
    commitCache.dropRoot(root);
    try {
      await ipc.closeRepo(root);
    } catch {
      /* the handle is dropped backend-side regardless */
    }
    if (root !== this.root) return;
    const next = this.tabs[Math.min(i, this.tabs.length - 1)];
    if (next) {
      await this.activate(next);
    } else {
      this.status = null;
      this.applyLists();
      this.compare = null;
      this.error = null;
    }
  }

  /** Enter Compare mode (or re-point it): A = `from`, B = `to` (defaults to the checked-out branch). */
  startCompare(from: string, to?: string) {
    settings.open = false;
    layout.prs = false;
    this.compare = { from, to: to || this.status?.branch.head || 'HEAD' };
  }

  /** Move one side of an active comparison to another ref. */
  setCompareSide(side: 'from' | 'to', ref: string) {
    if (this.compare) this.compare = { ...this.compare, [side]: ref };
  }

  swapCompare() {
    if (this.compare) this.compare = { from: this.compare.to, to: this.compare.from };
  }

  endCompare() {
    this.compare = null;
  }

  async init(path: string) {
    if (await this.run(() => ipc.initRepo(path))) {
      this.remember(this.status!.root);
      this.notify('Initialized repository');
    }
  }

  async pickAndOpen() {
    const path = await ipc.pickFolder();
    if (path) await this.open(path);
  }

  async refresh() {
    const root = this.root;
    if (root) await this.run(() => ipc.getStatus(root));
  }

  /**
   * Refresh only what a filesystem event can have changed. A plain working-tree edit costs one `status` spawn;
   * the branch/tag/stack/undo fan-out runs only when refs or HEAD moved. Unchanged status is left untouched so
   * views keyed on `statusRev` do not refetch.
   */
  async refreshFor(scopes: ChangeScope[]) {
    // An empty list means "unknown": treat it as a refs change, which does the full refresh.
    for (const s of scopes.length ? scopes : (['refs'] as ChangeScope[])) this.pendingScopes.add(s);
    await this.drainPending();
  }

  private pendingScopes = new Set<ChangeScope>();
  private draining = false;

  /**
   * Events arriving while a refresh runs (or while the window is hidden) are merged and handled in one pass
   * afterwards, so a burst of file changes costs one refresh instead of a queue of git spawns.
   */
  async drainPending() {
    if (this.draining || document.visibilityState === 'hidden') return;
    this.draining = true;
    try {
      while (this.pendingScopes.size) {
        const batch = [...this.pendingScopes];
        this.pendingScopes.clear();
        await this.refreshScopes(batch);
      }
    } finally {
      this.draining = false;
    }
  }

  /**
   * Quiet by design: unlike `run`, it leaves `busy` and the error banner alone and keeps an unchanged status.
   * A background fetch that brings nothing still touches `.git/refs`, so anything louder makes the UI flicker.
   */
  private async refreshScopes(scopes: ChangeScope[]) {
    const root = this.root;
    if (!root) return;
    const refs = scopes.includes('refs');
    try {
      if (refs || scopes.includes('status')) {
        const next = await ipc.getStatus(root);
        if (root !== this.root) return;
        const prev = this.status!;
        const changed = !sameJson(next, prev);
        const moved = headMoved(prev, next);
        if (changed) {
          this.status = next;
          this.statusRev++;
          if (prev.branch.oid !== next.branch.oid) this.historyRev++;
        }
        if (moved) void this.refreshUndoState();
        // Branches and tags can change while the status stays the same.
        if (refs || moved) {
          void this.refreshBranches();
          void this.refreshStashesAndTags(moved);
        }
        if (refs || changed) void this.refreshBisect();
        if (refs) void this.refreshLog();
      }
      if (!refs && scopes.includes('stash')) {
        await this.load(root, ipc.stashes(root), () => this.stashes, (v) => (this.stashes = v));
      }
    } catch {
      /* a failed background probe is retried by the next event */
    }
  }

  /** Run an operation that returns fresh status (integrations) with the usual busy/error handling. */
  async apply(fn: (root: string) => Promise<RepoStatus>, done?: string): Promise<boolean> {
    const root = this.root;
    if (!root || !(await this.run(() => fn(root)))) return false;
    this.historyRev++;
    if (done) this.notify(done);
    return true;
  }

  async stage(paths: string[]) {
    const root = this.root;
    if (root) await this.run(() => ipc.stage(root, paths));
  }

  async unstage(paths: string[]) {
    const root = this.root;
    if (root) await this.run(() => ipc.unstage(root, paths));
  }

  async discard(paths: string[]) {
    const root = this.root;
    if (root) await this.run(() => ipc.discard(root, paths));
  }

  async commit(summary: string, description: string, noVerify = false): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.commit(root, summary, description, noVerify));
    if (ok) this.notify('Committed');
    return ok;
  }

  async amend(summary: string, description: string, noVerify = false): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.amend(root, summary, description, noVerify));
    if (ok) this.notify('Amended');
    return ok;
  }

  async refreshBisect() {
    const root = this.root;
    if (!root) return;
    if (this.status?.operation !== 'bisecting') {
      this.bisect = null;
      return;
    }
    try {
      await this.load(root, ipc.bisectState(root), () => this.bisect, (v) => (this.bisect = v));
    } catch {
      /* the banner falls back to a generic message */
    }
  }

  async bisectStart(bad: string, good: string): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.bisectStart(root, bad, good));
    if (ok) {
      this.historyRev++;
      this.notify('Bisect started');
    }
    return ok;
  }

  async bisectMark(verdict: 'good' | 'bad' | 'skip'): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.bisectMark(root, verdict));
    if (ok) this.historyRev++;
    return ok;
  }

  async bisectReset(): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.bisectReset(root));
    if (ok) {
      this.historyRev++;
      this.notify('Bisect finished');
    }
    return ok;
  }

  async refreshBranches() {
    const root = this.root;
    if (!root) return;
    try {
      await this.load(root, ipc.branches(root), () => this.branches, (v) => (this.branches = v));
    } catch {
      /* the sidebar list is informational; status errors are surfaced elsewhere */
    }
  }

  /**
   * Each list appears as soon as its own command returns. `full` also reloads the stack and submodule lists,
   * which cost several git spawns each.
   */
  async refreshStashesAndTags(full = true) {
    const root = this.root;
    if (!root) return;
    try {
      const jobs = [
        this.load(root, ipc.stashes(root), () => this.stashes, (v) => (this.stashes = v)),
        this.load(root, ipc.tags(root), () => this.tags, (v) => (this.tags = v)),
        this.load(root, ipc.remotes(root), () => this.remotes, (v) => (this.remotes = v)),
        this.load(root, ipc.worktrees(root), () => this.worktrees, (v) => (this.worktrees = v)),
      ];
      if (full) {
        jobs.push(
          this.load(root, ipc.stack(root), () => this.stack, (v) => (this.stack = v)),
          this.load(root, ipc.submodules(root), () => this.submodules, (v) => (this.submodules = v)),
        );
      }
      await Promise.all(jobs);
    } catch {
      /* informational lists */
    }
  }

  /** After a failure that leaves the repo mid-operation (merge conflict): pick up the new state, keep the error. */
  private async syncStatusQuietly() {
    const root = this.root;
    if (!root) return;
    try {
      const next = await ipc.getStatus(root);
      if (root !== this.root) return;
      this.status = next;
      this.statusRev++;
      void this.refreshBranches();
    } catch {
      /* the original error is already shown */
    }
  }

  /** Stage or unstage chosen hunks/lines of one file using the diff context currently displayed. */
  async applySelection(path: string, selection: HunkSelection[], stage: boolean): Promise<boolean> {
    const root = this.root;
    if (!root || selection.length === 0) return false;
    return this.run(() => ipc.applySelection(root, path, selection, stage, this.diffContext));
  }

  /** Remote used when none is chosen: the upstream's remote, else origin, else the first one. */
  get defaultRemote(): string | null {
    const up = this.status?.branch.upstream?.split('/')[0];
    if (up && this.remotes.some((r) => r.name === up)) return up;
    return this.remotes.find((r) => r.name === 'origin')?.name ?? this.remotes[0]?.name ?? null;
  }

  async rebase(onto: string) {
    const root = this.root;
    if (root && (await this.run(() => ipc.rebase(root, onto)))) {
      this.historyRev++;
      this.notify(`Rebased onto ${onto}`);
    }
  }

  async rebaseAction(action: 'continue' | 'skip' | 'abort') {
    const root = this.root;
    if (!root) return;
    const op = this.status?.operation;
    const label = op === 'cherry-picking' ? 'Cherry-pick' : op === 'reverting' ? 'Revert' : 'Rebase';
    if (await this.run(() => ipc.rebaseAction(root, action))) {
      this.historyRev++;
      this.notify(this.status?.operation ? 'Next commit applied' : action === 'abort' ? `${label} aborted` : `${label} finished`);
    }
  }

  /** One-off history edit of a single commit (drop, squash, reword, move...). */
  async editCommit(oid: string, action: HistoryAction, message: string | null = null, done = 'History rewritten'): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.editCommit(root, oid, action, message));
    if (ok) {
      this.historyRev++;
      this.notify(this.status?.operation === 'rebasing' ? 'Stopped for editing' : done);
    }
    return ok;
  }

  async rebaseInteractive(start: string, items: TodoItem[]): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.rebaseInteractive(root, start, items));
    if (ok) {
      this.historyRev++;
      this.notify(this.status?.operation === 'rebasing' ? 'Stopped for editing' : 'History rewritten');
    }
    return ok;
  }

  /** Interactive rebase of the current branch onto `onto`, from an edited plan. */
  async rebaseInteractiveOnto(onto: string, items: TodoItem[]): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.rebaseInteractiveOnto(root, onto, items));
    if (ok) {
      this.historyRev++;
      this.notify(this.status?.operation === 'rebasing' ? 'Stopped for editing' : `Rebased onto ${onto}`);
    }
    return ok;
  }

  async createFixup(oid: string, kind: 'fixup' | 'amend'): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.createFixup(root, oid, kind));
    if (ok) this.notify(kind === 'fixup' ? 'Fixup commit created' : 'Amend commit created');
    return ok;
  }

  async autosquash(oid: string): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.autosquash(root, oid));
    if (ok) this.notify('Fixups squashed');
    return ok;
  }

  async amendOld(oid: string): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.amendOld(root, oid));
    if (ok) this.notify('Commit amended');
    return ok;
  }

  async revert(oids: string[]): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.revert(root, oids));
    if (ok) this.notify(oids.length === 1 ? 'Commit reverted' : 'Commits reverted');
    return ok;
  }

  /** The unpushed commit the current changes belong in, or `null` (the error is shown). */
  async findFixupBase(): Promise<string | null> {
    const root = this.root;
    if (!root) return null;
    try {
      return await ipc.findFixupBase(root);
    } catch (e) {
      this.error = errorMessage(e);
      return null;
    }
  }

  async setAuthor(oid: string, author: string | null): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.setAuthor(root, oid, author));
    if (ok) {
      this.historyRev++;
      this.notify(this.status?.operation === 'rebasing' ? 'Paused on a conflict' : 'Author changed');
    }
    return ok;
  }

  async addCoAuthor(oid: string, who: string): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.addCoAuthor(root, oid, who));
    if (ok) {
      this.historyRev++;
      this.notify(this.status?.operation === 'rebasing' ? 'Paused on a conflict' : 'Co-author added');
    }
    return ok;
  }

  async removeFromCommit(oid: string, path: string, selection: HunkSelection[]): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.removeFromCommit(root, oid, path, selection, this.diffContext));
    if (ok) {
      this.historyRev++;
      this.notify('Removed from commit');
    }
    return ok;
  }

  /** Move lines out of a commit into the index (`newMessage` null) or a new commit after it. */
  async movePatch(oid: string, path: string, selection: HunkSelection[], newMessage: string | null): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.movePatch(root, oid, path, selection, this.diffContext, newMessage));
    if (ok) {
      this.historyRev++;
      this.notify(this.status?.operation === 'rebasing' ? 'Paused on a conflict' : newMessage === null ? 'Moved to the index' : 'Moved to a new commit');
    }
    return ok;
  }

  async addWorktree(path: string, start: string | null, newBranch: string | null): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.addWorktree(root, path, start, newBranch));
    if (ok) {
      void this.refreshStashesAndTags();
      this.notify('Worktree added');
    }
    return ok;
  }

  async removeWorktree(path: string, force: boolean): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.removeWorktree(root, path, force));
    if (ok) {
      void this.refreshStashesAndTags();
      this.notify('Worktree removed');
    }
    return ok;
  }

  toggleBase(oid: string, subject: string) {
    const root = this.root;
    if (!root) return;
    this.baseMark = this.baseMark?.oid === oid ? null : { root, oid, subject };
  }

  /** Replay the commits after the marked base onto `onto`. */
  async rebaseOntoBase(onto: string): Promise<boolean> {
    const root = this.root;
    const base = this.baseMark;
    if (!root || !base || base.root !== root) return false;
    const ok = await this.run(() => ipc.rebaseOntoBase(root, onto, base.oid));
    if (ok) {
      this.historyRev++;
      this.baseMark = null;
      this.notify(`Rebased onto ${onto}`);
    }
    return ok;
  }

  async moveToBranch(oid: string, name: string): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.moveToBranch(root, oid, name));
    if (ok) {
      this.historyRev++;
      this.notify(`Moved to ${name}`);
    }
    return ok;
  }

  toggleCopied(oid: string) {
    this.copied = this.copied.includes(oid) ? this.copied.filter((o) => o !== oid) : [...this.copied, oid];
  }

  clearCopied() {
    this.copied = [];
  }

  /** `order` lists commit ids oldest first so the pick replays them in history order. */
  async pasteCopied(order: (oids: string[]) => string[]): Promise<boolean> {
    const root = this.root;
    if (!root || this.copied.length === 0) return false;
    const oids = order(this.copied);
    const ok = await this.run(() => ipc.cherryPick(root, oids));
    if (ok) {
      this.historyRev++;
      this.notify(oids.length === 1 ? 'Cherry-picked' : `Cherry-picked ${oids.length} commits`);
    }
    // A conflict hands the pick over to git (continue/skip/abort), so the copies are consumed either way.
    if (ok || this.lastKind === 'Conflict') this.copied = [];
    return ok;
  }

  async addRemote(name: string, url: string): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.addRemote(root, name, url));
    if (ok) this.notify(`Added remote ${name}`);
    return ok;
  }

  async removeRemote(name: string) {
    const root = this.root;
    if (root && (await this.run(() => ipc.removeRemote(root, name)))) this.notify(`Removed remote ${name}`);
  }

  /** Run a network call with the fetch/push spinner and cancel support. */
  private async networked<T>(kind: 'fetch' | 'push', fn: () => Promise<T>): Promise<T | null> {
    const root = this.root;
    if (root) this.setSyncing(root, kind);
    try {
      const v = await fn();
      this.error = null;
      return v;
    } catch (e) {
      this.lastKind = e && typeof e === 'object' && 'kind' in e ? String((e as { kind: unknown }).kind) : null;
      if (this.lastKind === 'Cancelled') this.notify('Cancelled');
      else this.error = errorMessage(e);
      return null;
    } finally {
      if (root) this.setSyncing(root, null);
      void this.refreshLog();
    }
  }

  async fetchRemote(name: string) {
    const root = this.root;
    if (!root) return;
    const st = await this.networked('fetch', () => ipc.fetchOne(root, name));
    if (st && root !== this.root) this.outdated.add(root);
    else if (st) {
      this.status = st;
      this.statusRev++;
      this.historyRev++;
      void this.refreshBranches();
      void this.refreshStashesAndTags();
      this.notify(`Fetched ${name}`);
    }
  }

  async listRemoteTags(remote: string): Promise<RemoteTag[] | null> {
    const root = this.root;
    return root ? this.networked('fetch', () => ipc.remoteTags(root, remote)) : null;
  }

  async pushTag(remote: string, tag: string) {
    const root = this.root;
    if (root && (await this.networked('push', () => ipc.pushTag(root, remote, tag)))) this.notify(`Pushed ${tag} to ${remote}`);
  }

  async deleteRemoteTag(remote: string, tag: string): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = (await this.networked('push', () => ipc.deleteRemoteTag(root, remote, tag))) !== null;
    if (ok) this.notify(`Deleted ${tag} on ${remote}`);
    return ok;
  }

  async refreshUndoState() {
    const root = this.root;
    if (!root) return;
    try {
      await this.load(root, ipc.undoState(root), () => this.undoState, (v) => (this.undoState = v));
    } catch {
      /* the buttons just stay as they were */
    }
  }

  async undo() {
    const root = this.root;
    const label = this.undoState.undo;
    if (!root || !label) return;
    const ok = await confirmDialog.ask(
      t('cf.undo.title'),
      t('cf.undo.body', { label }),
      { confirmLabel: t('cf.undo') },
    );
    if (ok && (await this.run(() => ipc.undo(root)))) {
      this.historyRev++;
      this.notify('Undone');
    }
  }

  async redo() {
    const root = this.root;
    if (!root || !this.undoState.redo) return;
    if (await this.run(() => ipc.redo(root))) {
      this.historyRev++;
      this.notify('Redone');
    }
  }

  /** Reset to HEAD and delete untracked files; the backend saves everything as a stash first. */
  async nukeWorkingTree(): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.nukeWorkingTree(root));
    if (ok) this.notify('Working tree cleaned (backup kept in Stashes)');
    return ok;
  }

  /** Create a branch at a specific commit without switching to it. */
  async createBranchAt(name: string, start: string) {
    const root = this.root;
    if (root && (await this.run(() => ipc.createBranch(root, name, start, false)))) this.notify(`Created ${name}`);
  }

  async resolveConflict(path: string, choices: Resolution[]): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.resolveConflict(root, path, choices));
    if (ok) this.notify(`Resolved ${path}`);
    return ok;
  }

  async resolveConflictSide(path: string, side: 'ours' | 'theirs'): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.resolveConflictSide(root, path, side));
    if (ok) this.notify(`Took ${side} for ${path}`);
    return ok;
  }

  async resolveDeleted(path: string, keep: boolean): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.resolveDeleted(root, path, keep));
    if (ok) this.notify(keep ? `Kept ${path}` : `Deleted ${path}`);
    return ok;
  }

  async stashPush(message: string, includeUntracked = true) {
    const root = this.root;
    if (root && (await this.run(() => ipc.stashPush(root, message, includeUntracked)))) this.notify('Stashed changes');
  }

  async stashScoped(message: string, scope: StashScope, paths: string[] = []) {
    const root = this.root;
    if (root && (await this.run(() => ipc.stashPushScoped(root, message, scope, paths)))) this.notify('Stashed changes');
  }

  async stashRename(index: number, message: string) {
    const root = this.root;
    if (root && (await this.run(() => ipc.stashRename(root, index, message)))) this.notify('Renamed stash');
  }

  async stashBranch(index: number, name: string) {
    const root = this.root;
    if (root && (await this.run(() => ipc.stashBranch(root, index, name)))) this.notify(`Created ${name} from stash`);
  }

  async stashAction(index: number, action: 'apply' | 'pop' | 'drop') {
    const root = this.root;
    if (!root) return;
    if (await this.run(() => ipc.stashAction(root, index, action))) {
      this.notify(action === 'apply' ? 'Applied stash' : action === 'pop' ? 'Popped stash' : 'Dropped stash');
    }
  }

  async createTag(name: string, message = '', target: string | null = null) {
    const root = this.root;
    if (root && (await this.run(() => ipc.createTag(root, name, target, message)))) this.notify(`Tagged ${name}`);
  }

  async deleteTag(name: string) {
    const root = this.root;
    if (root && (await this.run(() => ipc.deleteTag(root, name)))) this.notify(`Deleted tag ${name}`);
  }

  async merge(branch: string, mode: 'ff' | 'no-ff' | 'squash') {
    const root = this.root;
    if (root && (await this.run(() => ipc.merge(root, branch, mode)))) {
      this.historyRev++;
      this.notify(`Merged ${branch}`);
    }
  }

  async abortMerge() {
    const root = this.root;
    if (root && (await this.run(() => ipc.abortMerge(root)))) this.notify('Merge aborted');
  }

  async reset(target: string, mode: 'soft' | 'mixed' | 'hard') {
    const root = this.root;
    if (root && (await this.run(() => ipc.reset(root, target, mode)))) {
      this.historyRev++;
      this.notify(`Reset (${mode}) to ${target}`);
    }
  }

  async checkout(name: string, remote = false) {
    const root = this.root;
    if (!root) return;
    if (await this.run(() => ipc.checkout(root, name, remote, false))) return void this.notify(`On ${name}`);
    if (this.lastKind !== 'DirtyWorktree') return;
    const ok = await confirmDialog.ask(
      t('cf.dirty.title'),
      t('cf.dirty.body', { name }),
      { confirmLabel: t('cf.dirty') },
    );
    this.error = null;
    if (ok && (await this.run(() => ipc.checkout(root, name, remote, true)))) this.notify(`On ${name} (changes re-applied)`);
  }

  /** Create a branch off `start` (HEAD when null), and check it out unless `checkout` is false. */
  async createBranch(name: string, start: string | null = null, checkout = true) {
    const root = this.root;
    if (root && (await this.run(() => ipc.createBranch(root, name, start, checkout)))) this.notify(`Created ${name}`);
  }

  async renameBranch(old: string, name: string) {
    const root = this.root;
    if (root && (await this.run(() => ipc.renameBranch(root, old, name)))) this.notify(`Renamed to ${name}`);
  }

  /** Switch back to the branch that was checked out before this one (`git switch -`). */
  async checkoutPrevious() {
    const root = this.root;
    if (!root) return;
    const name = await ipc.previousBranch(root).catch(() => null);
    if (name) await this.checkout(name);
    else this.notify(t('top.noPrevious'));
  }

  /** Track `upstream` from `branch`; `null` stops tracking. */
  async setUpstream(branch: string, upstream: string | null) {
    const root = this.root;
    if (root && (await this.run(() => ipc.setUpstream(root, branch, upstream)))) {
      this.notify(upstream ? `${branch} now tracks ${upstream}` : `${branch} no longer tracks a branch`);
    }
  }

  /** Delete a branch on its remote (`origin/feature`). The local branch and tracking ref are not touched by git beyond pruning. */
  async deleteRemoteBranch(name: string): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    this.setSyncing(root, 'push');
    try {
      const ok = await this.run(() => ipc.deleteRemoteBranch(root, name));
      if (ok) this.notify(`Deleted ${name} on the remote`);
      return ok;
    } finally {
      this.setSyncing(root, null);
    }
  }

  /** Add paths to `.gitignore`, or to the private `.git/info/exclude` when `local`. */
  async addIgnore(paths: string[], local: boolean) {
    const root = this.root;
    if (root && (await this.run(() => ipc.addIgnore(root, paths, local)))) {
      this.notify(local ? 'Added to .git/info/exclude' : 'Added to .gitignore');
    }
  }

  async deleteBranch(name: string, force: boolean): Promise<boolean> {
    const root = this.root;
    if (!root || !(await this.run(() => ipc.deleteBranch(root, name, force)))) return false;
    this.notify(`Deleted ${name}`);
    return true;
  }

  /** Delete several local branches at once (cleanup). Some may go even when others fail, so reload either way. */
  async deleteBranches(names: string[]): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.deleteBranches(root, names));
    if (ok) this.notify(names.length === 1 ? `Deleted ${names[0]}` : `Deleted ${names.length} branches`);
    else void this.refreshBranches();
    return ok;
  }

  async sync(op: 'fetch' | 'pull' | 'push', force = false, strategy: PullStrategy | null = null) {
    const root = this.root;
    if (!root) return;
    this.setSyncing(root, op);
    const tip = this.status?.branch.oid;
    const fn = op === 'fetch' ? () => ipc.fetch(root) : op === 'pull' ? () => ipc.pull(root, strategy) : () => ipc.push(root, force);
    try {
      if (await this.run(fn)) {
        // Another tab is on screen by now: the result was parked for the tab and reloads when it is shown again.
        if (this.root === root) this.historyRev++;
        // Not when already up to date, or when another tab is on screen by now.
        if (op === 'pull' && this.root === root && this.status?.branch.oid !== tip) this.pulledRev++;
        this.notify(op === 'fetch' ? 'Fetched' : op === 'pull' ? 'Pulled' : 'Pushed');
      } else if (op === 'pull' && !strategy && /divergent branches|not possible to fast-forward/i.test(this.error ?? '')) {
        // Local and remote both have new commits and no pull strategy is configured (or it is ff-only): ask once.
        this.error = null;
        const pick = await confirmDialog.choose(t('cf.pullDiverged.title'), t('cf.pullDiverged.body', { upstream: this.status?.branch.upstream ?? t('cf.forcePush.upstream') }), [t('cf.pullDiverged.merge'), t('cf.pullDiverged.rebase')]);
        if (pick !== null) {
          this.setSyncing(root, null);
          await this.sync('pull', false, pick === 0 ? 'merge' : 'rebase');
        }
      } else if (op === 'push' && !force && /non-fast-forward|fetch first|\[rejected\]/i.test(this.error ?? '')) {
        // A rebased or amended branch is rejected by a plain push; offer the lease-protected force push.
        this.error = null;
        const ok = await confirmDialog.ask(
          t('cf.forcePush.title'),
          t('cf.forcePush.body', { upstream: this.status?.branch.upstream ?? t('cf.forcePush.upstream') }),
          { confirmLabel: t('cf.forcePush'), danger: true },
        );
        if (ok) {
          this.setSyncing(root, null);
          await this.sync('push', true);
        }
      }
    } finally {
      this.setSyncing(root, null);
    }
  }

  /** Whether a background fetch may start: nothing else is running and the repository is not mid-operation. */
  canAutoFetch(root: string): boolean {
    if (this.busyBy[root] || this.syncingBy[root]) return false;
    if (root === this.root) return !this.status?.operation && this.remotes.length > 0;
    // A background tab's lists may not have loaded, so its remotes are not checked: with none, fetch does nothing.
    return !this.snapshots.get(root)?.status.operation;
  }

  /** Fetch a tab that is not on screen. The watcher marks it outdated if anything arrived. */
  async fetchInBackground(root: string) {
    try {
      await ipc.fetchInBackground(root);
      delete this.fetchErrors[root];
    } catch (e) {
      if (this.tabs.includes(root)) this.fetchErrors[root] = errorMessage(e);
    }
    await this.refreshCounts(root);
  }

  /** Quiet fetch of the open tab: no spinner, toast or error banner. */
  async autoFetch() {
    const root = this.root;
    if (!root) return;
    try {
      const before = this.branchSignature();
      const next = await ipc.autoFetch(root);
      if (root !== this.root) {
        this.setCounts(root, next.branch);
        return this.markOutdated(root);
      }
      delete this.fetchErrors[root];
      // Swap in new objects only when something differs: a fresh-but-equal status or branch list would still
      // re-render the sidebar and make open diffs, the status bar and the time machine reload for nothing.
      const statusChanged = !sameJson(next, this.status);
      if (statusChanged) this.status = next;
      await this.refreshBranches();
      // Only reload the history list (and lose its scroll position) when the fetch changed something visible.
      if (this.branchSignature() !== before) this.historyRev++;
      if (statusChanged) this.statusRev++;
    } catch (e) {
      if (this.tabs.includes(root)) this.fetchErrors[root] = errorMessage(e);
    } finally {
      this.fetchRev++;
    }
  }

  async addSubmodule(url: string, path: string, branch: string | null): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.addSubmodule(root, url, path, branch));
    if (ok) this.notify('Submodule added');
    return ok;
  }

  /** Init and check out one submodule (or all of them); `remote` moves to the tracked branch tip. */
  async updateSubmodules(path: string | null, remote: boolean): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.updateSubmodules(root, path, remote));
    if (ok) this.notify(remote ? 'Submodules updated from remote' : 'Submodules updated');
    return ok;
  }

  async syncSubmodules(): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.syncSubmodules(root));
    if (ok) this.notify('Submodule URLs synced');
    return ok;
  }

  async removeSubmodule(path: string): Promise<boolean> {
    const root = this.root;
    if (!root) return false;
    const ok = await this.run(() => ipc.removeSubmodule(root, path));
    if (ok) this.notify('Submodule removed');
    return ok;
  }

  /** Push the current branch and every stacked branch that differs from its upstream. */
  async pushStack(force: boolean) {
    const root = this.root;
    if (!root) return;
    this.setSyncing(root, 'push');
    try {
      if (await this.run(() => ipc.pushStack(root, force))) {
        this.historyRev++;
        this.notify('Stack pushed');
      }
    } finally {
      this.setSyncing(root, null);
    }
  }

  /** Stop the running fetch/pull/push; the backend kills git and reports `Cancelled`. */
  async cancelSync() {
    const root = this.root;
    if (root && this.syncing) await ipc.cancelOp(root).catch(() => {});
  }

  async refreshLog() {
    if (!this.logWanted) return;
    try {
      this.commands = (await ipc.commandLog()).slice(-60); // the panel shows the last 60
    } catch {
      /* the log is informational */
    }
  }
}

export const repo = new RepoStore();
