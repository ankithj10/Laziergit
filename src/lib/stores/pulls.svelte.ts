// The pull request inbox: cached listings per repository, and checking a request out.
import { errorMessage, ipc, type PrBranch } from '../ipc';
import { t } from '../i18n';
import { sampleInbox } from '../../dev/tempPulls'; // TEMP
import { dedupe, worktreePath, type PrFilter, type PrItem } from '../pulls';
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
  at: number;
}

const TTL = 2 * 60_000;
const RETURN_KEY = 'lazier-git.pr-return';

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
  private lists = $state.raw<Record<string, Listing>>({});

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

  get loading(): boolean {
    return this.shown.some((s) => s.list.loading);
  }

  /** Failures worth showing. In the all-repositories view, ones the inbox cannot list are passed over. */
  get errors(): { root: string; message: string }[] {
    return this.shown.flatMap((s) => (s.list.error && !(this.allRepos && s.list.unsupported) ? [{ root: s.root, message: s.list.error }] : []));
  }

  /** Requests of the current repository waiting on the user, from what has been loaded. */
  get waiting(): number {
    const list = repo.root ? this.lists[`open\n${repo.root}`] : undefined;
    return list?.items.filter((p) => p.review_requested && !p.draft).length ?? 0;
  }

  async load(force = false) {
    const state = this.state;
    await Promise.all(this.roots.map((root) => this.loadOne(root, state, force)));
  }

  private async loadOne(root: string, state: PrStateTab, force: boolean) {
    const key = `${state}\n${root}`;
    const old = this.lists[key];
    if (old && (old.loading || (!force && Date.now() - old.at < TTL))) return;
    const put = (l: Listing) => (this.lists = { ...this.lists, [key]: l });
    put({ items: old?.items ?? [], error: null, unsupported: false, loading: true, at: 0 });
    try {
      const inbox = import.meta.env.DEV ? await sampleInbox(root, state) : await ipc.listPullRequests(root, state); // TEMP
      put({ items: inbox.items.map((p) => ({ ...p, root, provider: inbox.provider })), error: null, unsupported: false, loading: false, at: Date.now() });
    } catch (e) {
      const message = errorMessage(e);
      const unsupported = /supports GitHub and Azure|no remotes|cannot tell which hosting|not a recognizable/.test(message);
      put({ items: [], error: message, unsupported, loading: false, at: Date.now() });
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
