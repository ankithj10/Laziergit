// The pull request inbox: cached listings per repository, and checking a request out.
import { errorMessage, ipc, type PrBranch } from '../ipc';
import { t } from '../i18n';
import { sampleInbox } from '../../dev/tempPulls'; // TEMP
import { addDetails, dedupe, isWaiting, keepDetails, savedRow, waitingDiffers, worktreePath, type PrFilter, type PrItem } from '../pulls';
import { settings } from '../settings/settings.svelte';
import { confirmDialog } from './confirm.svelte';
import { layout } from './layout.svelte';
import { repo } from './repo.svelte';

export type PrStateTab = 'open' | 'merged' | 'closed';

/** Where to go back to after a checkout that stashed changes. */
export interface ReturnTo {
  root: string;
  from: string;
  number: number;
  message: string;
}

interface Listing {
  items: PrItem[];
  error: string | null;
  /** The repository has no provider the inbox supports. */
  unsupported: boolean;
  loading: boolean;
  /** The load shows no spinner: there is something to read meanwhile, or nobody asked for it. */
  quiet: boolean;
  /** When the last attempt ended, successful or not. */
  at: number;
  /** When `items` were listed. */
  updated: number;
}

interface Saved {
  items: PrItem[];
  updated: number;
}

const TTL = 2 * 60_000;
const RETURN_KEY = 'lazier-git.pr-return';
/** Open lists as last seen, so they show at once after a restart. */
const CACHE_KEY = 'lazier-git.pr-cache';
const CACHED_REPOS = 20;
/** `selected` after the selected request left its list: nothing is picked until the user picks. */
export const GONE = '';

function loadCache(): Record<string, Listing> {
  const out: Record<string, Listing> = {};
  try {
    const saved: Record<string, Saved> = JSON.parse(localStorage.getItem(CACHE_KEY) ?? '{}');
    for (const [root, s] of Object.entries(saved)) {
      if (!Array.isArray(s?.items) || !s.items.every((p) => typeof p?.url === 'string' && typeof p.title === 'string')) continue;
      out[`open\n${root}`] = { items: s.items, error: null, unsupported: false, loading: false, quiet: true, at: 0, updated: s.updated };
    }
  } catch {
    /* nothing saved, or unreadable */
  }
  return out;
}

function loadReturn(): ReturnTo | null {
  try {
    return JSON.parse(localStorage.getItem(RETURN_KEY) ?? 'null');
  } catch {
    return null;
  }
}

class Pulls {
  filter = $state<PrFilter>('all');
  state = $state<PrStateTab>('open');
  allRepos = $state(false);
  query = $state('');
  /** URL of the selected request. */
  selected = $state<string | null>(null);
  /** A checkout is under way. */
  busy = $state(false);
  returnTo = $state<ReturnTo | null>(loadReturn());
  private lists = $state.raw<Record<string, Listing>>(loadCache());
  /** Requests waiting on the user per repository, from whichever answer is newest. */
  private counts = $state.raw<Record<string, { n: number; at: number }>>({});

  /** Per repository: whether its provider's CLI is installed. */
  private cli = $state.raw<Record<string, boolean>>({});

  /** The list is offered only with the integration turned on and the CLI there to serve it. */
  get available(): boolean {
    if (import.meta.env.DEV) return !!repo.root; // TEMP
    return settings.data.showPrState && !!repo.root && !!this.cli[repo.root];
  }

  /** Look for the current repository's CLI, and leave the list if it cannot be offered. */
  async detect() {
    if (import.meta.env.DEV) return; // TEMP
    const root = repo.root;
    if (!settings.data.showPrState) this.forget();
    if (!root || !settings.data.showPrState) {
      layout.prs = false;
      return;
    }
    const found = await ipc.prCliInstalled(root).catch(() => false);
    this.cli = { ...this.cli, [root]: found };
    if (!found && repo.root === root) layout.prs = false;
  }

  private key(root: string) {
    return `${this.state}\n${root}`;
  }

  /** Repositories in view, the current one first. */
  get roots(): string[] {
    const cur = repo.root;
    if (!cur) return [];
    return this.allRepos ? [cur, ...repo.tabs.filter((r) => r !== cur)] : [cur];
  }

  private get shown(): { root: string; list: Listing }[] {
    return this.roots.flatMap((root) => {
      const list = this.lists[this.key(root)];
      return list ? [{ root, list }] : [];
    });
  }

  get items(): PrItem[] {
    return dedupe(this.shown.flatMap((s) => s.list.items));
  }

  /** A load worth a spinner is under way. */
  get loading(): boolean {
    return this.shown.some((s) => s.list.loading && !s.list.quiet);
  }

  /** When the oldest list in view was listed; 0 when none has been. */
  get updated(): number {
    const times = this.shown.map((s) => s.list.updated).filter(Boolean);
    return times.length ? Math.min(...times) : 0;
  }

  /** Failures worth showing. In the all-repositories view, ones the inbox cannot list are passed over. */
  get errors(): { root: string; message: string }[] {
    return this.shown.flatMap((s) => (s.list.error && !(this.allRepos && s.list.unsupported) ? [{ root: s.root, message: s.list.error }] : []));
  }

  /** Requests of the current repository waiting on the user, as last heard. */
  get waiting(): number {
    return (repo.root && this.counts[repo.root]?.n) || 0;
  }

  private count(root: string, n: number, at: number) {
    if ((this.counts[root]?.at ?? 0) <= at) this.counts = { ...this.counts, [root]: { n, at } };
  }

  async load(force = false) {
    const state = this.state;
    await Promise.all(this.roots.map((root) => this.loadOne(root, state, force)));
  }

  /** The background check behind the badge. Resolves to `false` when something failed. */
  async watch(roots: string[]): Promise<boolean> {
    const started = Date.now();
    const report = await ipc.prWaiting(roots);
    let ok = !report.failed;
    for (const { root, items } of report.repos) {
      if (!settings.data.showPrState) break;
      this.count(root, items.length, started);
      const key = `open\n${root}`;
      if (!waitingDiffers(items, this.lists[key]?.items)) continue;
      // Something new: have the list ready before it is asked for. One repository at a time.
      await this.loadOne(root, 'open', true, true);
      if (this.lists[key]?.error) ok = false;
    }
    return ok;
  }

  private put(key: string, list: Listing) {
    const old = this.lists[key];
    this.lists = { ...this.lists, [key]: list };
    // A refresh must not move the selection to another request under the user's hands.
    const picked = this.selected;
    if (picked && old?.items.some((p) => p.url === picked) && !list.items.some((p) => p.url === picked) && !this.items.some((p) => p.url === picked)) {
      this.selected = GONE;
    }
  }

  /** `quiet` is for loads nobody asked for. A forced load that is not quiet shows a spinner. */
  private async loadOne(root: string, state: PrStateTab, force: boolean, quiet = false) {
    const key = `${state}\n${root}`;
    const old = this.lists[key];
    if (old?.loading) {
      // Asked for by hand while loading in the background: show that it is on its way.
      if (force && !quiet) this.put(key, { ...old, quiet: false });
      return;
    }
    if (old && !force && Date.now() - old.at < TTL) return;
    const before: Listing = old ?? { items: [], error: null, unsupported: false, loading: false, quiet: false, at: 0, updated: 0 };
    this.put(key, { ...before, loading: true, quiet: quiet || (!force && before.updated > 0) });
    const started = Date.now();
    try {
      const inbox = import.meta.env.DEV ? await sampleInbox(root, state) : await ipc.listPullRequests(root, state); // TEMP
      if (!settings.data.showPrState && !import.meta.env.DEV) return; // TEMP
      const fresh = inbox.items.map((p) => ({ ...p, root, provider: inbox.provider }));
      const items = keepDetails(fresh, this.lists[key]?.items ?? []);
      this.put(key, { items, error: null, unsupported: false, loading: false, quiet: true, at: Date.now(), updated: Date.now() });
      if (state === 'open') {
        this.count(root, items.filter(isWaiting).length, started);
        this.save(root);
      }
      if (inbox.provider === 'github' && !import.meta.env.DEV) await this.loadDetails(root, state, items); // TEMP
    } catch (e) {
      const message = errorMessage(e);
      const unsupported = /supports GitHub and Azure|no remotes|cannot tell which hosting|not a recognizable/.test(message);
      // What was listed before stays readable.
      const now = this.lists[key] ?? before;
      this.put(key, { ...now, items: unsupported ? [] : now.items, error: message, unsupported, loading: false, at: Date.now() });
    }
  }

  /** The second step: descriptions, checks and sizes, which are slower to list. */
  private async loadDetails(root: string, state: PrStateTab, items: PrItem[]) {
    const key = `${state}\n${root}`;
    const details = await ipc.pullRequestDetails(root, state, items.map((p) => p.number));
    const list = this.lists[key];
    if (!list) return;
    this.put(key, { ...list, items: addDetails(list.items, details) });
    if (state === 'open') this.save(root);
  }

  private save(root: string) {
    const list = this.lists[`open\n${root}`];
    if (!list) return;
    try {
      const saved: Record<string, Saved> = JSON.parse(localStorage.getItem(CACHE_KEY) ?? '{}');
      saved[root] = { items: list.items.map(savedRow), updated: list.updated };
      const newest = Object.entries(saved).sort((a, b) => b[1].updated - a[1].updated).slice(0, CACHED_REPOS);
      localStorage.setItem(CACHE_KEY, JSON.stringify(Object.fromEntries(newest)));
    } catch {
      /* the list then lasts for this session only */
    }
  }

  /** Drop everything listed, saved copies included: the integration is off. */
  private forget() {
    this.lists = {};
    this.counts = {};
    try {
      localStorage.removeItem(CACHE_KEY);
    } catch {
      /* nothing was saved then */
    }
  }

  async openInBrowser(p: PrItem) {
    try {
      await ipc.openPullRequest(p.root, p.url);
    } catch (e) {
      repo.error = errorMessage(e);
    }
  }

  async copyLink(p: PrItem) {
    try {
      await navigator.clipboard.writeText(p.url);
      repo.notify(t('host.copied'));
    } catch (e) {
      repo.error = errorMessage(e);
    }
  }

  /** Make the request's repository the current tab. */
  private async enter(root: string): Promise<boolean> {
    if (repo.root !== root) await repo.activate(root);
    return repo.root === root && !!repo.status;
  }

  private async prepare(p: PrItem): Promise<PrBranch | null> {
    repo.notify(t('pr.fetching', { number: p.number }));
    try {
      return await ipc.preparePrBranch(p.root, p.number, p.url, p.head, p.fork);
    } catch (e) {
      repo.error = errorMessage(e);
      return null;
    } finally {
      void repo.refreshLog();
    }
  }

  async checkout(p: PrItem) {
    if (this.busy) return;
    this.busy = true;
    try {
      if (!(await this.enter(p.root))) return;
      const branch = p.fork ? `pr/${p.number}` : p.head;
      let stash = false;
      if (repo.status!.entries.length && repo.status!.branch.head !== branch) {
        const count = repo.status!.entries.length;
        const picked = await confirmDialog.choose(
          t('pr.dirty.title', { number: p.number }),
          t('pr.dirty.body', { count, branch: repo.status!.branch.head ?? 'HEAD' }),
          [t('pr.dirty.stash'), t('pr.dirty.worktree'), t('pr.dirty.bring')],
        );
        if (picked === null) return;
        if (picked === 1) return await this.addWorktree(p);
        stash = picked === 0;
      }
      const ready = await this.prepare(p);
      if (!ready) return;
      if (ready.worktree) return await this.openWorktree(ready.worktree, ready.branch);
      const head = repo.status!.branch.head;
      if (head !== ready.branch) {
        const from = head ?? repo.status!.branch.oid ?? 'HEAD';
        const message = `LazierGit: before PR #${p.number} (${Date.now()})`;
        if (stash && !(await repo.apply((r) => ipc.stashPushScoped(r, message, 'all', [])))) return;
        if (!(await repo.apply((r) => ipc.checkout(r, ready.branch, false, false)))) {
          // Stay where the user was, with their changes back.
          const failure = repo.error;
          if (stash) await this.popStash(p.root, message);
          repo.error = failure;
          return;
        }
        if (stash) this.setReturn({ root: p.root, from, number: p.number, message });
      }
      layout.prs = false;
      repo.notify(t(ready.stale ? 'pr.onStale' : 'pr.on', { branch: ready.branch }));
    } finally {
      this.busy = false;
    }
  }

  async worktree(p: PrItem) {
    if (this.busy) return;
    this.busy = true;
    try {
      if (await this.enter(p.root)) await this.addWorktree(p);
    } finally {
      this.busy = false;
    }
  }

  private async addWorktree(p: PrItem) {
    const ready = await this.prepare(p);
    if (!ready) return;
    if (ready.worktree) return this.openWorktree(ready.worktree, ready.branch);
    if (repo.status?.branch.head === ready.branch) {
      repo.error = t('pr.alreadyHere', { branch: ready.branch });
      return;
    }
    const path = worktreePath(p.root, p.number);
    if (!(await confirmDialog.ask(t('pr.worktree.title', { number: p.number }), t('pr.worktree.body', { branch: ready.branch, path }), { confirmLabel: t('pr.worktree.create') }))) return;
    if (await repo.addWorktree(path, ready.branch, null)) await this.openWorktree(path, ready.branch);
  }

  private async openWorktree(path: string, branch: string) {
    await repo.open(path);
    if (repo.error) return;
    layout.prs = false;
    repo.notify(t('pr.inWorktree', { branch }));
  }

  private setReturn(r: ReturnTo | null) {
    this.returnTo = r;
    try {
      if (r) localStorage.setItem(RETURN_KEY, JSON.stringify(r));
      else localStorage.removeItem(RETURN_KEY);
    } catch {
      /* the banner then lasts for this session only */
    }
  }

  private async popStash(root: string, message: string): Promise<boolean> {
    try {
      const found = (await ipc.stashes(root)).find((s) => s.message.includes(message));
      return !!found && (await repo.apply((r) => ipc.stashAction(r, found.index, 'pop')));
    } catch (e) {
      repo.error = errorMessage(e);
      return false;
    }
  }

  dismissReturn() {
    this.setReturn(null);
  }

  /** Switch back to the branch left for a request and bring the stashed changes with it. */
  async goBack() {
    const r = this.returnTo;
    if (!r || this.busy) return;
    this.busy = true;
    try {
      if (!(await this.enter(r.root))) return;
      // A detached HEAD was remembered by its commit id, which checkout detaches onto.
      if (!(await repo.apply((root) => ipc.checkout(root, r.from, false, false)))) return;
      // The stash stays listed if it could not be re-applied; the error says why.
      if (await this.popStash(r.root, r.message)) repo.notify(t('pr.restored', { branch: r.from }));
      this.setReturn(null);
    } finally {
      this.busy = false;
    }
  }
}

export const pulls = new Pulls();
