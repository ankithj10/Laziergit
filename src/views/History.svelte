<script lang="ts">
  import { onDestroy, onMount, untrack } from 'svelte';
  import { pane } from '../lib/stores/pane.svelte';
  import { historyCache as cache } from '../lib/stores/historyCache';
  import { commitCache } from '../lib/stores/commitCache';
  import { registerAction } from '../lib/keymap/actions.svelte';
  import { errorMessage, ipc, type CommitEntry, type CommitFile, type HistoryAction } from '../lib/ipc';
  import { GraphLayout } from '../lib/graph';
  import { confirmDialog } from '../lib/stores/confirm.svelte';
  import { menu, type MenuItem } from '../lib/stores/menu.svelte';
  import { repo, saveScope } from '../lib/stores/repo.svelte';
  import { shortDate } from '../lib/time';
  import { t } from '../lib/i18n';
  import { authorColor } from '../lib/settings/custom';
  import { settings } from '../lib/settings/settings.svelte';
  import { integrations } from '../lib/stores/integrations.svelte';
  import DiffView from '../lib/ui/DiffView.svelte';
  import FilePicker from '../lib/ui/FilePicker.svelte';
  import Icon from '../lib/ui/Icon.svelte';
  import MidName from '../lib/ui/MidName.svelte';
  import RebaseBoard from '../lib/ui/RebaseBoard.svelte';
  import BlameView from '../lib/ui/BlameView.svelte';

  const PAGE = 300;
  let shownSig = '';

  /** Replaced as a whole on every page, never edited in place, so it skips Svelte's per-object proxies. */
  let commits = $state.raw<CommitEntry[]>([]);
  let done = $state(false);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let search = $state('');
  /** Only commits that touch this file or folder (relative to the repository root). */
  let pathFilter = $state('');
  let selected = $state.raw<CommitEntry | null>(null);
  /** Full message of the selected commit minus the subject (the list only has the subject). */
  let body = $state('');
  let files = $state.raw<CommitFile[]>([]);
  let filePath = $state<string | null>(null);
  /** The commit whose file list has arrived, so "changes no files" does not flash while loading. */
  let loadedFiles = $state<string | null>(null);
  let seq = 0;
  let boardStart = $state<string | null>(null);
  let fileMode = $state<'diff' | 'blame'>('diff');
  /** The commit details are hidden so the file list and diff fill the panel. */
  let expanded = $state(false);
  /** Reword editor for the selected commit. */
  let rewording = $state(false);
  let rewordText = $state('');
  /** "Move to new branch" name field for the selected commit. */
  let moving = $state(false);
  let moveName = $state('');
  /** "Start bisect" form: the selected commit is the bad end by default. */
  let bisecting = $state(false);
  let bisectBad = $state('');
  let bisectGood = $state('');
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  /** Row under the pointer: its links to parents and children stay lit while the rest of the graph dims. */
  let hovered = $state<number | null>(null);
  /** True just after the first page arrives, so the lines draw themselves in once. */
  let drawing = $state(false);
  let drawTimer: ReturnType<typeof setTimeout> | undefined;

  /** Run the draw-in once for what is on screen. CSS-only, and the windowed list keeps it to a few dozen elements. */
  function playDraw() {
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    drawing = true;
    clearTimeout(drawTimer);
    drawTimer = setTimeout(() => (drawing = false), 2200);
  }

  async function load(reset: boolean) {
    const root = repo.root;
    if (!root || (loading && !reset)) return;
    const mine = ++seq;
    const sig = shownSig;
    loading = true;
    try {
      const page = await ipc.logPage(root, reset ? 0 : commits.length, PAGE, search.trim() || null, pathFilter.trim() || null, repo.historyBranch ?? (repo.historyScope === 'current' ? 'HEAD' : null));
      if (mine !== seq) return;
      // Only the windowed (visible) rows and lines exist in the DOM, so the draw-in costs little at any size.
      if (reset && page.length && (commits.length === 0 || replayOnLoad)) playDraw();
      if (reset) replayOnLoad = false;
      commits = reset ? page : [...commits, ...page];
      done = page.length < PAGE;
      // Show the newest commit by default: when nothing is selected yet, and whenever another branch's history is opened.
      if (reset && page.length && (selectFirst || !selected)) {
        selectFirst = false;
        const next = page.find(isHeadCommit) ?? page[0];
        void select(next);
        // After a pull the list may be scrolled away from the new tip.
        if (revealTip) reveal(page.indexOf(next));
        revealTip = false;
      }
      error = null;
      if (!search.trim() && !pathFilter.trim()) cache.set(root, { commits, done, sig });
    } catch (e) {
      if (mine === seq) error = errorMessage(e);
    } finally {
      if (mine === seq) loading = false;
    }
  }

  // Reload from the top whenever the repository or its history changes. `load` reads `loading`, which
  // must not become a dependency: each load would otherwise schedule the next one.
  // Each repository's rows are kept per tab: switching back paints them at once, and the reload only
  // runs if the history changed meanwhile. Rows of the previous tab never linger under the new one.
  let shownRoot: string | null = null;
  /** Set when the branch or scope being viewed changes, so the draw-in plays once the new page lands. */
  let replayOnLoad = false;
  /** The next page that lands replaces the selection with the checked-out commit, else its first one. */
  let selectFirst = false;
  /** Set with `selectFirst` after a pull: also scroll the list to that commit. */
  let revealTip = false;
  let shownPull = repo.pulledRev;
  let shownView = `${repo.historyBranch}|${repo.historyScope}`;
  $effect(() => {
    const root = repo.root;
    const sig = `${repo.historyRev}|${repo.historyBranch}|${repo.historyScope}`;
    const view = `${repo.historyBranch}|${repo.historyScope}`;
    const pulled = repo.pulledRev;
    untrack(() => {
      if (pulled !== shownPull) {
        shownPull = pulled;
        // Another branch's history is left alone: the pull did not change it.
        if (!viewingOther) selectFirst = revealTip = true;
      }
      if (view !== shownView) {
        shownView = view;
        replayOnLoad = true;
        selectFirst = true;
      }
      if (root !== shownRoot) {
        shownRoot = root;
        selected = null;
        hovered = null;
        scrollTop = 0;
        if (listEl) listEl.scrollTop = 0;
        const hit = root ? cache.get(root) : undefined;
        commits = hit?.commits ?? [];
        done = hit?.done ?? false;
        // Opening the view or switching tabs replays the draw-in over the cached rows (an empty tab plays it when its first page lands).
        if (hit?.commits.length) playDraw();
        if (hit && hit.sig === sig) {
          seq++;
          loading = false;
          shownSig = sig;
          if (commits.length) void select(commits.find(isHeadCommit) ?? commits[0]);
          return;
        }
      }
      shownSig = sig;
      void load(true);
    });
  });

  function onSearch() {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => void load(true), 250);
  }

  function onScroll(e: Event) {
    const el = e.currentTarget as HTMLElement;
    scrollTop = el.scrollTop;
    if (!done && !loading && el.scrollTop + el.clientHeight > el.scrollHeight - 400) void load(false);
  }

  async function select(c: CommitEntry) {
    selected = c;
    rewording = moving = bisecting = false;
    identity = null;
    const root = repo.root;
    if (!root) return;
    // A commit seen before paints in the same frame; only a new one waits on git.
    const hit = commitCache.peek(root, c.oid);
    if (hit) {
      files = hit.files;
      loadedFiles = c.oid;
      filePath = hit.files[0]?.path ?? null;
      body = hit.body;
      return;
    }
    files = [];
    loadedFiles = null;
    filePath = null;
    body = '';
    try {
      const d = await commitCache.load(root, c.oid);
      if (selected?.oid !== c.oid) return;
      files = d.files;
      loadedFiles = c.oid;
      filePath = d.files[0]?.path ?? null;
      body = d.body;
    } catch (e) {
      if (selected?.oid === c.oid) error = errorMessage(e);
    }
  }

  /** Viewing another branch's history: its commits are not the checked-out ones, so they can't be rewritten here. */
  const viewingOther = $derived(!!repo.historyBranch && repo.historyBranch !== repo.status?.branch.head);
  const locked = $derived(repo.busy || !!repo.status?.operation || viewingOther);

  function setScope(scope: 'all' | 'current') {
    repo.historyBranch = null;
    repo.historyScope = scope;
    saveScope(scope);
  }

  function scopeMenu(e: MouseEvent) {
    const pick = repo.historyBranch ? null : repo.historyScope;
    const mark = (s: 'all' | 'current') => (pick === s ? '✓ ' : '');
    menu.toggle({
      at: e.currentTarget as HTMLElement,
      items: [
        { label: mark('all') + t('hi.scope.all'), icon: 'branch', run: () => setScope('all') },
        { label: mark('current') + t('hi.scope.current'), icon: 'branch', run: () => setScope('current') },
      ],
    });
  }

  // A branch filter belongs to one repository, and ends when the branch is deleted or renamed.
  let filterRoot = repo.root;
  $effect(() => {
    const root = repo.root;
    const name = repo.historyBranch;
    if (!name) return;
    if (root !== filterRoot || (repo.branches.length && !repo.branches.some((b) => b.name === name))) repo.historyBranch = null;
  });
  $effect(() => {
    filterRoot = repo.root;
  });
  // Tell the layout whether the commit panel has something to show.
  $effect(() => {
    pane.hasCommit = !!selected;
  });
  onDestroy(() => (pane.hasCommit = false));
  // Nothing left to show, or the panel was swapped for another: drop back into place.
  $effect(() => {
    if (!selected || pane.active !== 'commits' || repo.compare) expanded = false;
  });

  /** Capture phase, so Escape collapses the diff before the file list acts on it. Other panels keep their own Escape. */
  function onExpandedKey(e: KeyboardEvent) {
    if (!expanded || e.key !== 'Escape' || menu.current || confirmDialog.current) return;
    const at = e.target as HTMLElement;
    // The file picker's open list closes itself first.
    if (at.closest('[data-picker-pop]')) return;
    if (at !== document.body && !at.closest('.detail')) return;
    e.preventDefault();
    e.stopPropagation();
    expanded = false;
  }
  const hasStaged = $derived(!!repo.status?.entries.some((e) => e.staged));
  const isHead = $derived(!!selected && commits[0]?.oid === selected.oid);
  const isRoot = $derived(!!selected && selected.parents.length === 0);
  const isMerge = $derived(!!selected && selected.parents.length > 1);

  async function rewrite(action: HistoryAction, title: string, text: string, label: string, done: string) {
    if (!selected) return;
    if (await confirmDialog.ask(title, `${text}\n\n${t('hi.rewriteNote')}`, { confirmLabel: label })) {
      await repo.editCommit(selected.oid, action, null, done);
    }
  }

  async function startReword() {
    const root = repo.root;
    if (!root || !selected) return;
    try {
      rewordText = await ipc.commitMessage(root, selected.oid);
      rewording = true;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function applyReword() {
    if (!selected || !rewordText.trim()) return;
    if (await repo.editCommit(selected.oid, 'reword', rewordText, t('hi.toast.message'))) {
      rewording = false;
      selected = null;
    }
  }

  async function applyMove() {
    const name = moveName.trim();
    if (!selected || !name) return;
    if (await repo.moveToBranch(selected.oid, name)) {
      moving = false;
      moveName = '';
    }
  }

  /** Author / co-author editor for the selected commit. */
  let identity = $state<'author' | 'coauthor' | null>(null);
  let identityText = $state('');

  function openIdentity(kind: 'author' | 'coauthor') {
    identity = identity === kind ? null : kind;
    identityText = kind === 'author' && selected ? `${selected.author} <${selected.email}>` : '';
  }

  async function applyIdentity() {
    const who = identityText.trim();
    if (!selected || !who || !identity) return;
    const ok = identity === 'author' ? await repo.setAuthor(selected.oid, who) : await repo.addCoAuthor(selected.oid, who);
    if (ok) identity = null;
  }

  async function resetAuthor() {
    if (!selected) return;
    const ok = await confirmDialog.ask(t('hi.resetAuthor.title'), `${t('hi.resetAuthor.body', { subject: selected.subject })}\n\n${t('hi.rewriteNote')}`, { confirmLabel: t('hi.resetAuthor') });
    if (ok && (await repo.setAuthor(selected.oid, null))) identity = null;
  }

  /** Select the unpushed commit that the staged (else unstaged) changes belong in. */
  async function findFixupBase() {
    const oid = await repo.findFixupBase();
    if (!oid) return;
    search = '';
    pathFilter = '';
    const hit = commits.find((c) => c.oid === oid);
    if (hit) await select(hit);
    else error = t('hi.err.baseNotLoaded', { oid: oid.slice(0, 7) });
  }

  function openBisect() {
    bisectBad = selected?.oid ?? '';
    bisectGood = '';
    bisecting = !bisecting;
  }

  async function applyBisect() {
    if (!bisectBad.trim() || !bisectGood.trim()) return;
    if (await repo.bisectStart(bisectBad.trim(), bisectGood.trim())) bisecting = false;
  }

  const mark = (oid: string) => repo.bisect?.marks.find((m) => m.oid === oid)?.verdict;

  async function amendInto() {
    if (!selected) return;
    const ok = await confirmDialog.ask(t('hi.amend.title'), `${t('hi.amend.body', { subject: selected.subject })}\n\n${t('hi.rewriteNote')}`, { confirmLabel: t('hi.amend') });
    if (ok) await repo.amendOld(selected.oid);
  }

  async function revertSelected() {
    if (!selected) return;
    const ok = await confirmDialog.ask(t('hi.revert.title'), t('hi.revert.body', { subject: selected.subject }), { confirmLabel: t('hi.revert') });
    if (ok) await repo.revert([selected.oid]);
  }

  /** Copied commits in history order (oldest first), as cherry-pick wants them. */
  function oldestFirst(oids: string[]): string[] {
    const pos = (o: string) => {
      const i = commits.findIndex((c) => c.oid === o);
      return i < 0 ? Number.MAX_SAFE_INTEGER : i;
    };
    return [...oids].sort((a, b) => pos(b) - pos(a));
  }

  async function paste() {
    const n = repo.copied.length;
    const ok = await confirmDialog.ask(t('hi.paste.title'), t(n === 1 ? 'hi.paste.one' : 'hi.paste.many', { count: n, head: repo.status?.branch.head ?? 'HEAD' }), { confirmLabel: t('hi.paste.confirm') });
    if (ok) await repo.pasteCopied(oldestFirst);
  }

  /** Narrow the list to commits touching the selected file. */
  function fileHistory() {
    if (!filePath) return;
    pathFilter = filePath;
    void load(true);
  }

  /** From a blame line: show that commit if it is in the loaded page. */
  function jumpTo(oid: string) {
    const c = commits.find((x) => x.oid === oid);
    if (c) {
      fileMode = 'diff';
      void select(c);
    } else {
      search = '';
      error = t('hi.err.commitNotLoaded', { oid: oid.slice(0, 7) });
    }
  }

  function compareWith() {
    if (!selected) return;
    repo.startCompare(selected.oid);
  }

  const copyHash = (oid: string) => navigator.clipboard?.writeText(oid).then(() => repo.notify(t('hi.toast.hash')));

  /** Remote-tracking names, so `fix/x` (local) and `origin/x` (remote) are told apart by fact, not by slash. */
  const remoteNames = $derived(new Set(repo.branches.filter((b) => b.remote).map((b) => b.name)));
  /** Where each loaded commit sits: in main, pushed but not in main, or not on any remote yet. Null when the
   *  repository has no remote-tracking refs to judge by. */
  const placement = $derived.by(() => {
    if (!remoteNames.size) return null;
    const at = new Map(commits.map((c) => [c.oid, c]));
    const reach = (tips: CommitEntry[]) => {
      const seen = new Set<string>();
      const stack = tips.map((c) => c.oid);
      while (stack.length) {
        const o = stack.pop()!;
        if (seen.has(o) || !at.has(o)) continue;
        seen.add(o);
        stack.push(...at.get(o)!.parents);
      }
      return seen;
    };
    const names = (c: CommitEntry) => c.refs.map((r) => r.replace(/^HEAD -> /, ''));
    const pushed = reach(commits.filter((c) => names(c).some((r) => remoteNames.has(r))));
    const inMain = reach(commits.filter((c) => names(c).some((r) => /^(origin\/)?(main|master)$/.test(r))));
    return new Map(commits.map((c) => [c.oid, inMain.has(c.oid) ? 'g' : pushed.has(c.oid) ? 'a' : 'r'] as const));
  });
  const placeLabel = { g: t('hi.st.main'), a: t('hi.st.off'), r: t('hi.st.local') };
  const placeColor = { g: 'var(--green)', a: 'var(--amber)', r: 'var(--red)' };

  function chip(r: string): { text: string; cls: string } {
    if (r.startsWith('HEAD -> ')) return { text: r.slice(8), cls: 'head' };
    if (r.startsWith('tag: ')) return { text: r.slice(5), cls: 'tag' };
    if (r === 'HEAD') return { text: 'HEAD', cls: 'head' };
    const remote = remoteNames.size ? remoteNames.has(r) : r.includes('/');
    return { text: r, cls: remote ? 'remote' : 'local' };
  }

  // ---- actions, grouped by intent. The inspector shows three quick ones and three menus;
  //      right-click on a row offers every group at once. ----
  function editItems(): MenuItem[] {
    const c = selected!;
    return [
      { header: t('hi.g.edit') },
      { label: t('hi.reword.item'), icon: 'pencil', disabled: locked || isMerge, run: startReword },
      { label: t('hi.author'), icon: 'user', disabled: locked || isMerge, run: () => openIdentity('author') },
      { label: t('hi.coauthor'), icon: 'users', disabled: locked || isMerge, run: () => openIdentity('coauthor') },
      { header: t('hi.g.rewrite') },
      { label: t('hi.squash.item'), icon: 'squash', title: t('hi.squash.title'), disabled: locked || isMerge || isRoot, run: () => rewrite('squash', t('hi.squash.dlg'), t('hi.squash.body', { subject: c.subject }), t('hi.squash'), t('hi.toast.squash')) },
      { label: t('hi.fixup.item'), icon: 'fixup', title: t('hi.fixup.title'), disabled: locked || isMerge || isRoot, run: () => rewrite('fixup', t('hi.fixup.dlg'), t('hi.fixup.body', { subject: c.subject }), t('hi.fixup'), t('hi.toast.fixup')) },
      { label: t('hi.edit.item'), icon: 'pause', title: t('hi.edit.title'), disabled: locked || isMerge, run: () => rewrite('edit', t('hi.edit.dlg'), t('hi.edit.body', { subject: c.subject }), t('hi.edit'), t('hi.toast.edit')) },
      { label: t('hi.up.title'), icon: 'up', disabled: locked || isMerge || isHead, run: () => repo.editCommit(c.oid, 'move_up', null, t('hi.toast.moved')) },
      { label: t('hi.down.title'), icon: 'down', disabled: locked || isMerge || isRoot, run: () => repo.editCommit(c.oid, 'move_down', null, t('hi.toast.moved')) },
      { separator: true },
      { label: t('hi.drop.item'), icon: 'trash', danger: true, disabled: locked || isMerge, run: () => rewrite('drop', t('hi.drop.dlg'), t('hi.drop.body', { subject: c.subject }), t('hi.drop'), t('hi.toast.drop')) },
    ];
  }

  function rebaseItems(): MenuItem[] {
    const c = selected!;
    const based = repo.baseMark?.oid === c.oid;
    return [
      { header: t('hi.g.rebase') },
      { label: t('hi.rebaseFrom'), icon: 'rebase', disabled: locked || isMerge, run: () => (boardStart = c.oid) },
      { label: based ? t('hi.unmarkBase') : t('hi.markBase'), icon: 'flag', title: t('hi.markBase.title'), disabled: locked, run: () => repo.toggleBase(c.oid, c.subject) },
      { label: t('hi.moveBranch'), icon: 'branch', title: t('hi.moveBranch.title'), disabled: locked || isRoot, run: () => (moving = !moving) },
      { header: t('hi.g.fixups') },
      { label: t('hi.amendStaged'), icon: 'amend', title: hasStaged ? t('hi.amendStaged.title') : t('hi.amendStaged.none'), disabled: locked || isMerge || !hasStaged, run: amendInto },
      { label: t('hi.fixupCommit'), icon: 'fixup', title: t('hi.fixupCommit.title'), disabled: locked || !hasStaged, run: () => repo.createFixup(c.oid, 'fixup') },
      { label: t('hi.autosquash'), icon: 'squash', title: t('hi.autosquash.title'), disabled: locked || isMerge, run: () => repo.autosquash(c.oid) },
      { label: t('hi.findBase'), icon: 'search', title: t('hi.findBase.title'), disabled: locked, run: findFixupBase },
    ];
  }

  function moreItems(): MenuItem[] {
    const c = selected!;
    const copied = repo.copied.includes(c.oid);
    const custom = integrations.forContext('commits');
    return [
      { header: t('hi.g.integrate') },
      { label: copied ? t('hi.uncopy.item') : t('hi.copy.item'), icon: 'cherry', run: () => repo.toggleCopied(c.oid) },
      ...(repo.copied.length ? [{ label: t('hi.paste', { count: repo.copied.length }), icon: 'paste' as const, disabled: locked, run: paste }] : []),
      { label: t('hi.revert.item'), icon: 'revert', disabled: locked, run: revertSelected },
      { header: t('hi.g.inspect') },
      { label: t('hi.compare'), icon: 'compare', run: compareWith },
      { label: t('hi.bisect'), icon: 'target', title: t('hi.bisect.title'), disabled: locked, run: openBisect },
      { label: t('hi.copyHash'), icon: 'copy', run: () => copyHash(c.oid) },
      { label: t('host.openCommit'), icon: 'external', title: t('hi.openHost.title'), run: () => integrations.openLink('commit', c.oid) },
      ...(custom.length ? [{ header: t('cmd.menu') }, ...custom.map((i): MenuItem => ({ label: i.cmd.title, icon: 'terminal', run: () => integrations.start(i.cmd, i.source, { commit: c.oid }) }))] : []),
    ];
  }

  /** Blame and file history, listed in the diff bar's "more" menu. */
  const fileItems = (): MenuItem[] => [
    { label: t('hi.blame'), icon: 'user', run: () => (fileMode = 'blame') },
    { label: t('hi.fileHistory.title'), icon: 'filter', run: fileHistory },
    { separator: true },
  ];

  function openGroup(e: MouseEvent, items: () => MenuItem[]) {
    menu.toggle({ at: e.currentTarget as HTMLElement, items: items() });
  }

  async function rowMenu(e: MouseEvent, c: CommitEntry) {
    e.preventDefault();
    const at = { x: e.clientX, y: e.clientY };
    if (selected?.oid !== c.oid) void select(c);
    menu.open({ at, title: c.subject, items: [...rebaseItems(), { separator: true }, ...editItems(), { separator: true }, ...moreItems()] });
  }

  // ---- keyboard: the focused commit list and its file list each get their own actions ----
  let listEl: HTMLElement | undefined = $state();

  function moveSelection(to: (i: number) => number) {
    const i = selected ? commits.findIndex((c) => c.oid === selected!.oid) : -1;
    const j = Math.max(0, Math.min(commits.length - 1, to(i)));
    const next = commits[j];
    if (!next) return;
    void select(next);
    reveal(j);
  }

  /** The target row may not be rendered (windowed list), so scroll by arithmetic. */
  function reveal(i: number) {
    if (!listEl) return;
    const top = i * rh;
    if (top < listEl.scrollTop) listEl.scrollTop = top;
    else if (top + rh > listEl.scrollTop + listEl.clientHeight) listEl.scrollTop = top + rh - listEl.clientHeight;
  }

  /** The menu entry (rebase / edit / more groups) with one of these labels, if the selected commit allows it. */
  function menuEntry(...labels: string[]) {
    if (!selected) return undefined;
    const hit = [...rebaseItems(), ...editItems(), ...moreItems()].find((i) => 'label' in i && labels.includes(i.label));
    return hit && 'label' in hit && !hit.disabled ? hit : undefined;
  }

  function moveFile(delta: number) {
    const i = files.findIndex((f) => f.path === filePath);
    const next = files[Math.max(0, Math.min(files.length - 1, i + delta))];
    if (!next) return;
    filePath = next.path;
    listEl?.ownerDocument.querySelector<HTMLElement>(`[data-ctx="commitfiles"] .ff[title="${CSS.escape(next.path)}"]`)?.focus();
  }

  onMount(() => {
    const list = (id: string, title: string, keys: string[], run: () => unknown, o: { hint?: string; hidden?: boolean; enabled?: () => boolean } = {}) =>
      registerAction({ id: `commits.${id}`, title: `Commits: ${title}`, keys, context: 'commits', hint: o.hint, hidden: o.hidden, enabled: o.enabled ?? (() => commits.length > 0), run: () => void run() });
    /** An action backed by one of the commit menu entries, so keys and the right-click menu can never disagree. */
    const entry = (id: string, title: string, keys: string[], labels: string[], hint?: string) =>
      list(id, title, keys, () => { const e = menuEntry(...labels); if (e && 'run' in e) return e.run(); }, { hint, enabled: () => !!menuEntry(...labels) });
    const files$ = (id: string, title: string, keys: string[], run: () => unknown) =>
      registerAction({ id: `commitfiles.${id}`, title: `Commit files: ${title}`, keys, context: 'commitfiles', hidden: true, enabled: () => files.length > 0, run: () => void run() });
    const offs = [
      registerAction({ id: 'commits.expandDiff', title: 'Commits: expand or collapse the file diff', keys: ['x'], enabled: () => !!selected && pane.active === 'commits' && !repo.compare, run: () => { expanded = !expanded; } }),
      list('next', 'select next commit', ['arrowdown', 'j'], () => moveSelection((i) => i + 1), { hidden: true }),
      list('prev', 'select previous commit', ['arrowup', 'k'], () => moveSelection((i) => i - 1), { hidden: true }),
      list('first', 'select first commit', ['home'], () => moveSelection(() => 0), { hidden: true }),
      list('last', 'select last commit', ['end'], () => moveSelection(() => commits.length - 1), { hidden: true }),
      list('files', 'open the files of this commit', ['enter'], () => listEl?.ownerDocument.querySelector<HTMLElement>('[data-ctx="commitfiles"] .ff.sel, [data-ctx="commitfiles"] .ff')?.focus(), { hint: 'files', enabled: () => !!selected && files.length > 0 }),
      list('checkout', 'check out this commit (detached HEAD)', ['space'], () => selected && repo.checkout(selected.oid), { hint: 'checkout', enabled: () => !!selected && !locked }),
      entry('squash', 'squash into the commit below', ['s'], [t('hi.squash.item')], 'squash'),
      entry('fixup', 'fixup into the commit below', ['f'], [t('hi.fixup.item')], 'fixup'),
      entry('reword', 'reword', ['r'], [t('hi.reword.item')], 'reword'),
      entry('drop', 'drop', ['d'], [t('hi.drop.item')], 'drop'),
      entry('edit', 'edit (stop the rebase here)', ['e'], [t('hi.edit.item')]),
      entry('down', 'move down', ['alt+arrowdown'], [t('hi.down.title')]),
      entry('up', 'move up', ['alt+arrowup'], [t('hi.up.title')]),
      entry('amend', 'amend with the staged changes', ['A'], [t('hi.amendStaged')]),
      entry('fixupCommit', 'create a fixup commit', ['F'], [t('hi.fixupCommit')]),
      entry('autosquash', 'autosquash fixups above', ['S'], [t('hi.autosquash')]),
      entry('revert', 'revert', ['t'], [t('hi.revert.item')]),
      entry('copy', 'copy / uncopy for cherry-pick', ['C'], [t('hi.copy.item'), t('hi.uncopy.item')], 'cherry-pick'),
      list('paste', 'paste the copied commits', ['V'], () => paste(), { enabled: () => repo.copied.length > 0 && !locked }),
      entry('rebase', 'interactive rebase from here', ['i'], [t('hi.rebaseFrom')], 'rebase'),
      entry('base', 'mark / unmark as rebase base', ['B'], [t('hi.markBase'), t('hi.unmarkBase')]),
      entry('bisect', 'bisect', ['b'], [t('hi.bisect')]),
      list('hash', 'copy the commit hash', ['y'], () => selected && copyHash(selected.oid), { enabled: () => !!selected }),
      entry('host', 'open on the host', ['o'], [t('host.openCommit')]),
      files$('next', 'next file', ['arrowdown', 'j'], () => moveFile(1)),
      files$('prev', 'previous file', ['arrowup', 'k'], () => moveFile(-1)),
      files$('back', 'back to the commit list', ['escape', 'h'], () => listEl?.querySelector<HTMLElement>('.cr.sel')?.focus()),
    ];
    return () => offs.forEach((o) => o());
  });

  // ---- graph ----
  const filtered = $derived(!!search.trim() || !!pathFilter.trim());
  /** A filtered list has gaps between parents and children, so it gets plain dots instead of lanes. */
  /** The layout built so far and the commits it covers. A page appended to the same list only lays out the new rows. */
  let layout: { g: GraphLayout; src: CommitEntry[] } | null = null;
  const graph = $derived.by(() => {
    if (filtered) return null;
    const list = commits;
    let g = layout?.g;
    const src = layout?.src;
    if (g && src && src.length <= list.length && src.every((c, i) => c === list[i])) {
      if (src.length < list.length) g.extend(list.slice(src.length));
    } else {
      g = new GraphLayout();
      g.extend(list);
    }
    layout = { g, src: list };
    // A fresh object each run, so what reads it updates when rows were appended.
    return { g, n: list.length };
  });
  const LANE = 18;
  const rh = $derived(settings.data.density === 'compact' ? 30 : 36);
  /** One width for every row so subjects line up; very wide graphs are clipped rather than pushing text away. */
  const gw = $derived(graph ? Math.min(12, Math.max(1, graph.g.maxWidth)) * LANE + 14 : 36);
  const lx = (lane: number) => 18 + lane * LANE;
  /** Rows lit by the hovered commit: itself, its parents and its children. */
  const kinIndex = $derived.by(() => {
    const at = new Map<string, number>();
    const kids = new Map<string, number[]>();
    commits.forEach((c, i) => {
      at.set(c.oid, i);
      for (const p of c.parents) {
        const k = kids.get(p);
        if (k) k.push(i);
        else kids.set(p, [i]);
      }
    });
    return { at, kids };
  });
  const kinRows = $derived.by(() => {
    if (hovered === null || !graph) return null;
    const rel = new Set<number>([hovered]);
    const c = commits[hovered];
    if (!c) return rel;
    for (const p of c.parents) {
      const j = kinIndex.at.get(p);
      if (j !== undefined) rel.add(j);
    }
    for (const j of kinIndex.kids.get(c.oid) ?? []) rel.add(j);
    return rel;
  });

  // ---- row windowing: only the rows (and graph lines) near the viewport are in the DOM ----
  const OVERSCAN = 8;
  let scrollTop = $state(0);
  let viewH = $state(800);
  const winFirst = $derived(Math.max(0, Math.floor(scrollTop / rh) - OVERSCAN));
  const winLast = $derived(Math.min(commits.length, Math.ceil((scrollTop + viewH) / rh) + OVERSCAN));
  const windowRows = $derived(commits.slice(winFirst, winLast));
  const isHeadCommit = (c: CommitEntry) => c.refs.some((r) => r === 'HEAD' || r.startsWith('HEAD -> '));

  /** One continuous path per parent link, chained from the per-row segments, so the first-load animation
   *  draws each branch line in a single stroke instead of row by row. */
  const edges = $derived.by(() => {
    if (!graph) return [];
    // Only the rows near the viewport are chained, so the path strings never cover the whole loaded history.
    const by = new Map<string, { child: number; parent: string; color: number; d: string; r0: number; r1: number }>();
    for (let r = winFirst; r < winLast; r++) {
      if (r >= graph.n) break;
      for (const s of graph.g.segments(r)) {
        for (const child of s.kin) {
          const key = `${child}>${s.parent}`;
          const x1 = lx(s.x1);
          const x2 = lx(s.x2);
          const y1 = (r + s.y1) * rh;
          const y2 = (r + s.y2) * rh;
          const m = (y2 - y1) * 0.6;
          const part = x1 === x2 ? `L${x2} ${y2}` : `C${x1} ${y1 + m},${x2} ${y2 - m},${x2} ${y2}`;
          const e = by.get(key);
          if (e) {
            e.d += part;
            e.r1 = r + 1;
          } else by.set(key, { child, parent: s.parent, color: s.color, d: `M${x1} ${y1}${part}`, r0: r, r1: r + 1 });
        }
      }
    }
    return [...by.entries()].map(([key, e]) => ({ key, ...e }));
  });
  /** Stagger by the row a line starts on, so the wave runs down the list and nodes appear with their lines. */
  const drawDelay = (row: number) => `${Math.min(row, 60) * 30}ms`;

  /** Custom author colour from settings, else a stable one derived from the email. */
  function avatarColor(c: CommitEntry) {
    const custom = authorColor(settings.data.authorColors, c.author, c.email);
    if (custom) return custom;
    let h = 0;
    for (const ch of c.email || c.author) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
    return `var(--l${h % 5})`;
  }
  const initials = (name: string) => name.split(/\s+/).filter(Boolean).map((w) => w[0]).join('').slice(0, 2).toUpperCase();
</script>

<svelte:window onkeydowncapture={onExpandedKey} />

<div class="hwrap">
<div class="history">
  <div class="list-col">
    <div class="bar">
      <label class="field grow"><Icon name="search" size={14} /><input data-filter bind:value={search} oninput={onSearch} placeholder={t('hi.search.ph')} aria-label={t('hi.search.aria')} /></label>
      <button class="btn scope" title={t('hi.scope.title')} aria-haspopup="menu" onclick={scopeMenu}><Icon name="branch" size={14} /><span class="sc-l">{repo.historyBranch ?? (repo.historyScope === 'current' ? t('hi.scope.current') : t('hi.scope.all'))}</span><Icon name="chev" size={12} /></button>
      <label class="field path" title={t('hi.path.aria')}><Icon name="folder" size={14} /><input bind:value={pathFilter} oninput={onSearch} placeholder={t('hi.path.short')} aria-label={t('hi.path.aria')} /></label>
      {#if placement}
        <div class="legend"><span><i style:background="var(--green)"></i>{t('hi.st.main')}</span><span><i style:background="var(--amber)"></i>{t('hi.st.off')}</span><span><i style:background="var(--red)"></i>{t('hi.st.local')}</span></div>
      {/if}
    </div>
    <div class="ghead" style:--gw="{gw}px" aria-hidden="true"><span class="gl"></span><span></span><span class="au">{t('hi.col.author')}</span><span class="dt">{t('hi.col.date')}</span><span>{t('hi.col.commit')}</span></div>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="list" bind:this={listEl} class:hov={kinRows !== null} onmouseleave={() => (hovered = null)} onscroll={onScroll} bind:clientHeight={viewH} data-ctx="commits" tabindex="0" role="listbox" aria-label={t('hi.commits')} style:--gw="{gw}px" style:--rh="{rh}px">
      <div class="gin" style:height="{commits.length * rh}px">
      {#if graph}
        <svg class="gov" width={gw} height={commits.length * rh} aria-hidden="true">
          {#each edges as e (e.key)}
            <path class:draw={drawing} class:rel={hovered !== null && (e.child === hovered || e.parent === commits[hovered]?.oid)} pathLength="1" d={e.d} style:stroke="var(--l{e.color % 5})" style:animation-delay={drawing ? drawDelay(e.child) : null} />
          {/each}
          {#each windowRows as c, n (c.oid)}
            {@const i = winFirst + n}
            {@const lane = graph.g.lane(i)}
            {@const col = `var(--l${lane % 5})`}
            {@const headc = isHeadCommit(c)}
            <g class="node" class:fade={drawing} class:rel={kinRows?.has(i)} style:animation-delay={drawing ? drawDelay(i) : null}>
              {#if headc}<circle class="halo" cx={lx(lane)} cy={i * rh + rh / 2} r="8" style:stroke={col} />{/if}
              <circle cx={lx(lane)} cy={i * rh + rh / 2} r={c.parents.length > 1 ? 6.5 : 5} style:fill={headc ? col : 'var(--bg)'} style:stroke={col} />
              {#if c.parents.length > 1}<circle cx={lx(lane)} cy={i * rh + rh / 2} r="1.8" style:fill={col} />{/if}
            </g>
          {/each}
        </svg>
      {/if}
      {#each windowRows as c, n (c.oid)}
        {@const i = winFirst + n}
        {@const g = graph !== null && i < graph.n}
        <button class="cr" style:top="{i * rh}px" class:sel={selected?.oid === c.oid} role="option" aria-selected={selected?.oid === c.oid} data-oid={c.oid} onmouseenter={() => (hovered = i)} onclick={() => select(c)} oncontextmenu={(e) => rowMenu(e, c)}>
          {#if g}<span class="gcell"></span>{:else}
            <svg class="gr" width={gw} height={rh} aria-hidden="true"><circle cx="18" cy={rh / 2} r="4" style:fill="var(--bg)" style:stroke="var(--faint)" /></svg>
          {/if}
          <span class="msg">
            {#each c.refs as r}{@const ch = chip(r)}<span class="chip {ch.cls}" title={ch.text}>{#if ch.cls === 'head'}<Icon name="branch" size={11} />{:else if ch.cls === 'tag'}<Icon name="tag" size={11} />{:else if ch.cls === 'remote'}<Icon name="cloud" size={11} />{/if}<MidName name={ch.text} tail={10} /></span>{/each}
            {#if repo.copied.includes(c.oid)}<span class="flag copied">{t('hi.copied')}</span>{/if}
            {#if repo.baseMark?.oid === c.oid}<span class="flag copied">{t('hi.base')}</span>{/if}
            {#if mark(c.oid)}<span class="flag mk {mark(c.oid)}">{mark(c.oid)}</span>{/if}
            <span class="sub" title={c.subject}>{c.subject}</span>
          </span>
          <span class="au" title="{c.author} <{c.email}>"><span class="av" style:background={avatarColor(c)}>{initials(c.author)}</span><span class="an">{c.author}</span></span>
          <span class="dt">{shortDate(c.time)}</span>
          <span class="hs">{#if placement}<i style:background={placeColor[placement.get(c.oid) ?? 'r']} title={placeLabel[placement.get(c.oid) ?? 'r']}></i>{/if}{c.oid.slice(0, 7)}</span>
        </button>
      {/each}
      </div>
      {#if error}<div class="note err">{error}</div>{/if}
      {#if loading}<div class="note">{t('hi.loading')}</div>{/if}
      {#if !loading && !error && commits.length === 0}<div class="note">{search ? t('hi.noMatch') : t('hi.noCommits')}</div>{/if}
    </div>
      {#if repo.copied.length}
        <div class="tray" role="region" aria-label={t('hi.tray.aria')}>
          <div class="tchips">
            {#each oldestFirst(repo.copied) as oid (oid)}
              {@const tc = commits.find((c) => c.oid === oid)}
              <span class="tchip" title={tc?.subject ?? oid}>
                <button class="tgo" onclick={() => tc && select(tc)}><b>{oid.slice(0, 7)}</b> {tc?.subject ?? ''}</button>
                <button class="tx" aria-label={t('hi.uncopy.item')} title={t('hi.uncopy.item')} onclick={() => repo.toggleCopied(oid)}>×</button>
              </span>
            {/each}
          </div>
          <button class="btn sm" onclick={() => repo.clearCopied()}>{t('hi.tray.clear')}</button>
          <button class="btn sm pri" disabled={locked} onclick={paste}><Icon name="paste" />{t('hi.paste', { count: repo.copied.length })}</button>
        </div>
      {/if}
  </div>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="detail" class:expanded>
    {#if selected}
      <div class="insp">
        <div class="hrow">
          <span class="hash">{selected.oid.slice(0, 7)}</span>
          <button class="ib xs" aria-label={t('hi.copyHash')} title={t('hi.copyHash')} onclick={() => copyHash(selected!.oid)}><Icon name="copy" size={13} /></button>
          <span class="sp"></span>
          {#if placement}{@const pl = placement.get(selected.oid) ?? 'r'}<span class="spill"><i style:background={placeColor[pl]}></i>{placeLabel[pl]}</span>{/if}
        </div>
        <h2>{selected.subject}</h2>
        {#if body}<p class="body">{body}</p>{/if}
        <div class="who">
          <span class="av big" style:background={avatarColor(selected)}>{initials(selected.author)}</span>
          <div class="wn"><b>{selected.author}</b><small>{shortDate(selected.time)} · {selected.email}</small></div>
        </div>
        <dl class="kv">
          <dt>{t('hi.parents.label')}</dt><dd class="mono">{selected.parents.map((p) => p.slice(0, 7)).join(' · ') || '—'}</dd>
          <dt>{t('hi.refs.label')}</dt><dd>{#each selected.refs as r}{@const ch = chip(r)}<span class="chip {ch.cls}" title={ch.text}><MidName name={ch.text} tail={10} /></span>{:else}<span class="none">—</span>{/each}</dd>
        </dl>
        <div class="acts" role="toolbar" aria-label={t('hi.actions')}>
          <button class="tool" disabled={locked} title={t('hi.checkout.title')} onclick={() => repo.checkout(selected!.oid)}><Icon name="checkout" /><span class="tl">{t('hi.checkout')}</span></button>
          <button class="tool" class:on={repo.copied.includes(selected.oid)} title={t('hi.copy.title')} onclick={() => repo.toggleCopied(selected!.oid)}><Icon name="cherry" /><span class="tl">{repo.copied.includes(selected.oid) ? t('hi.uncopy') : t('hi.cherry')}</span></button>
          <button class="tool" disabled={locked} title={t('hi.revert')} onclick={revertSelected}><Icon name="revert" /><span class="tl">{t('hi.revert')}</span></button>
          <span class="div"></span>
          <button class="tool" aria-haspopup="menu" title={t('hi.g.editMenu')} onclick={(e) => openGroup(e, editItems)}><Icon name="pencil" /><span class="tl">{t('hi.g.edit')}</span><Icon name="chev" size={11} /></button>
          <button class="tool" aria-haspopup="menu" title={t('hi.g.fixupMenu')} onclick={(e) => openGroup(e, rebaseItems)}><Icon name="rebase" /><span class="tl">{t('hi.g.fixupMenu')}</span><Icon name="chev" size={11} /></button>
          <span class="sp"></span>
          <button class="tool" aria-haspopup="menu" aria-label={t('top.more')} title={t('top.more')} onclick={(e) => openGroup(e, moreItems)}><Icon name="more" /></button>
        </div>
        {#if bisecting}
          <form class="form" onsubmit={(e) => { e.preventDefault(); void applyBisect(); }}>
            <label class="bl">{t('hi.bisect.bad')}<input class="mname" bind:value={bisectBad} list="bisect-refs" aria-label={t('hi.bisect.bad.aria')} /></label>
            <label class="bl">{t('hi.bisect.good')}<input class="mname" bind:value={bisectGood} list="bisect-refs" placeholder={t('hi.bisect.good.ph')} aria-label={t('hi.bisect.good.aria')} /></label>
            <datalist id="bisect-refs">{#each [...repo.tags.map((x) => x.name), ...repo.branches.map((b) => b.name)] as r}<option value={r}></option>{/each}</datalist>
            <div class="racts">
              <button type="button" class="btn sm" onclick={() => (bisecting = false)}>{t('hi.cancel')}</button>
              <button type="submit" class="btn sm pri" disabled={locked || !bisectBad.trim() || !bisectGood.trim()}>{t('hi.bisect.start')}</button>
            </div>
          </form>
        {/if}
        {#if moving}
          <form class="form" onsubmit={(e) => { e.preventDefault(); void applyMove(); }}>
            <input class="mname" bind:value={moveName} placeholder={t('hi.move.ph')} aria-label={t('hi.move.ph')} />
            <div class="racts">
              <button type="button" class="btn sm" onclick={() => (moving = false)}>{t('hi.cancel')}</button>
              <button type="submit" class="btn sm pri" disabled={locked || !moveName.trim()}>{t('hi.move.go')}</button>
            </div>
          </form>
        {/if}
        {#if identity}
          <form class="form" onsubmit={(e) => { e.preventDefault(); void applyIdentity(); }}>
            <input class="mname" bind:value={identityText} placeholder={t('hi.identity.ph')} aria-label={identity === 'author' ? t('hi.identity.author.aria') : t('hi.identity.co.aria')} />
            <div class="racts">
              {#if identity === 'author'}<button type="button" class="btn sm" disabled={locked} title={t('hi.resetAuthor.btnTitle')} onclick={resetAuthor}>{t('hi.resetAuthor.btn')}</button>{/if}
              <button type="button" class="btn sm" onclick={() => (identity = null)}>{t('hi.cancel')}</button>
              <button type="submit" class="btn sm pri" disabled={locked || !identityText.trim()}>{identity === 'author' ? t('hi.setAuthor') : t('hi.addCoauthor')}</button>
            </div>
          </form>
        {/if}
        {#if rewording}
          <div class="form">
            <textarea bind:value={rewordText} rows="5" aria-label={t('hi.reword.aria')}></textarea>
            <div class="racts">
              <button class="btn sm" onclick={() => (rewording = false)}>{t('hi.cancel')}</button>
              <button class="btn sm pri" disabled={locked || !rewordText.trim()} onclick={applyReword}>{t('hi.reword')}</button>
            </div>
          </div>
        {/if}
      </div>
      <div class="dbody">
        {#snippet picker()}
          <FilePicker {files} path={filePath} onpick={(p) => (filePath = p)} />
        {/snippet}
        {#snippet blameTools()}
          <button class="btn sm" onclick={() => (fileMode = 'diff')}>{t('hi.diff')}</button>
          <button class="ib xs" aria-label={t('hi.fileHistory.title')} title={t('hi.fileHistory.title')} onclick={fileHistory}><Icon name="filter" size={13} /></button>
          {@const label = expanded ? t('diff.collapseTitle') : t('diff.expandTitle')}
          <button class="ib xs" aria-pressed={expanded} aria-label={label} title={label} onclick={() => (expanded = !expanded)}><Icon name={expanded ? 'collapse' : 'expand'} size={14} /></button>
        {/snippet}
        {#if filePath && repo.root && fileMode === 'blame'}
          <BlameView root={repo.root} path={filePath} rev={selected.oid} onselect={jumpTo} lead={picker} tools={blameTools} />
        {:else if filePath && repo.root}
          <DiffView root={repo.root} spec={{ kind: 'commit', oid: selected.oid, path: filePath }} removable={!locked && !isMerge} onrewritten={() => (selected = null)} {expanded} onexpand={() => (expanded = !expanded)} lead={picker} extraMenu={fileItems} />
        {:else if loadedFiles === selected.oid}
          <div class="nofiles">{t('picker.empty')}</div>
        {/if}
      </div>
    {:else}
      <div class="empty"><Icon name="history" size={28} /><h3>{t('hi.select')}</h3><p>{t('hi.select.note')}</p></div>
    {/if}
  </div>
</div>
</div>

{#if boardStart}<RebaseBoard start={boardStart} onclose={() => (boardStart = null)} />{/if}

<style>
  .hwrap { flex: 1; display: flex; min-height: 0; min-width: 0; container: hist / inline-size; }
  .history { flex: 1; display: flex; gap: 10px; min-height: 0; min-width: 0; }
  .list-col { border: 1px solid var(--line2); border-radius: 10px; overflow: hidden; background: var(--panel); flex: none; min-width: 0; display: flex; flex-direction: column; min-height: 0; container: hlist / inline-size; }
  .bar { display: flex; gap: 8px; align-items: center; padding: 8px 12px; border-bottom: 1px solid var(--line); }
  .bar .grow { flex: 1; min-width: 0; }
  .bar .scope { flex: none; max-width: 170px; height: 30px; }
  .bar .sc-l { overflow: hidden; text-overflow: ellipsis; }
  .bar .path { flex: 0 1 190px; min-width: 110px; }
  .bar .path input { font: 11px var(--mono); }

  /* Columns appear as the list gets wider: graph · message · (author) · (date) · commit. */
  .ghead, .cr { display: grid; grid-template-columns: var(--gw) minmax(0, 1fr) 0 0 92px; align-items: center; padding-right: 12px; }
  .ghead { height: 26px; border-bottom: 1px solid var(--line); font: 600 9.5px var(--mono); letter-spacing: .1em; text-transform: uppercase; color: var(--faint); flex: none; }
  .ghead span { overflow: hidden; white-space: nowrap; }
  /* Hidden columns keep their grid cell (visibility, not display) so later cells never shift left. */
  .ghead .au, .ghead .dt, .cr .au, .cr .dt { visibility: hidden; overflow: hidden; }
  .cr .an { display: none; }
  .list { flex: 1; overflow: auto; outline: 0; }
  .cr { position: absolute; left: 0; width: 100%; height: var(--rh); text-align: left; }
  .cr:hover { background: var(--hover); }
  .cr.sel { background: var(--sel); }
  .list:focus-visible .cr.sel { box-shadow: inset 0 0 0 1px var(--amber-line); }
  .gin { position: relative; }
  .gcell { display: block; height: var(--rh); }
  .gr { display: block; overflow: hidden; }
  .gov { position: absolute; left: 0; top: 0; pointer-events: none; overflow: hidden; z-index: 1; }
  .gov path { fill: none; stroke-width: 2.2; stroke-linecap: round; transition: opacity .2s; }
  .gov circle { stroke-width: 2.4; }
  /* Compositor-only (transform + opacity); animating `r` repainted the SVG every frame. Settles after a few pulses. */
  .gov .halo { fill: none; stroke-width: 2; transform-box: fill-box; transform-origin: center; will-change: transform, opacity; animation: pulse 2.2s 4 forwards; }
  @keyframes pulse { 0% { transform: scale(.88); opacity: .6; } 100% { transform: scale(1.9); opacity: 0; } }
  .gov .node { transition: opacity .2s; }
  /* First load: each branch line draws itself in as one stroke, staggered down the list. */
  .gov path.draw { stroke-dasharray: 1; stroke-dashoffset: 1; animation: draw 1s cubic-bezier(.3,.7,.2,1) forwards; }
  @keyframes draw { to { stroke-dashoffset: 0; } }
  .gov .node.fade { animation: nodein .35s ease-out backwards; }
  @keyframes nodein { from { opacity: 0; } }
  /* Hover: the commit's own links stay lit, the rest of the graph steps back. */
  .list.hov .gov path:not(.rel), .list.hov .gov .node:not(.rel) { opacity: .16; }
  .msg { display: flex; align-items: center; gap: 6px; min-width: 0; white-space: nowrap; padding-right: 10px; }
  /* Ref chips give way (middle-truncated) before the subject disappears. */
  .msg .chip { flex: 0 4 auto; min-width: 52px; }
  .sub { flex: 1 1 auto; min-width: min(45%, 140px); overflow: hidden; text-overflow: ellipsis; }
  .flag { font: 600 9.5px var(--mono); text-transform: uppercase; letter-spacing: .06em; flex: none; }
  .copied { color: var(--amber); }
  .tray { display: flex; align-items: center; gap: 8px; padding: 8px 12px; border-top: 1px solid var(--amber-line); background: var(--panel); flex: none; }
  .tchips { flex: 1; min-width: 0; display: flex; gap: 6px; overflow-x: auto; }
  .tchip { flex: none; max-width: 220px; display: inline-flex; align-items: center; border: 1px solid var(--amber-line); border-radius: 6px; font-size: 11px; }
  .tgo { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; padding: 2px 6px; color: var(--amber); }
  .tgo b { font-family: var(--mono); font-weight: 600; }
  .tx { padding: 2px 6px; color: var(--faint); border-left: 1px solid var(--amber-line); }
  .tx:hover { color: var(--text); background: var(--hover); }
  .mk.good { color: var(--green); } .mk.bad { color: var(--red); } .mk.skip { color: var(--faint); }
  .cr .au { display: flex; align-items: center; gap: 8px; min-width: 0; color: var(--dim); font-size: 12px; overflow: hidden; }
  .an { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .av { width: 20px; height: 20px; border-radius: 50%; display: grid; place-items: center; flex: none; font: 600 8.5px var(--mono); color: var(--on-lane); }
  .av.big { width: 30px; height: 30px; font-size: 10.5px; }
  .cr .dt { color: var(--faint); font-size: 12px; white-space: nowrap; }
  .hs { display: flex; align-items: center; gap: 7px; font: 400 10.5px var(--mono); color: var(--faint); }
  .hs i { width: 6px; height: 6px; border-radius: 50%; flex: none; }
  .ghead .gl { padding-left: 14px; }
  .legend { display: flex; gap: 14px; color: var(--faint); font: 500 10px var(--mono); white-space: nowrap; margin-left: auto; }
  .legend span { display: flex; align-items: center; gap: 6px; }
  .legend i { width: 7px; height: 7px; border-radius: 50%; }
  @container hlist (max-width: 760px) { .legend { display: none; } }
  @container hlist (min-width: 560px) {
    .ghead, .cr { grid-template-columns: var(--gw) minmax(0, 1fr) 34px 0 92px; }
    .cr .au { visibility: visible; }
  }
  @container hlist (min-width: 720px) {
    .ghead, .cr { grid-template-columns: var(--gw) minmax(0, 1fr) 150px 0 92px; }
    .ghead .au { visibility: visible; }
    .cr .an { display: block; }
  }
  @container hlist (min-width: 860px) {
    .ghead, .cr { grid-template-columns: var(--gw) minmax(0, 1fr) 150px 82px 92px; }
    .ghead .dt, .cr .dt { visibility: visible; }
  }
  .note { padding: 16px; color: var(--faint); font-style: italic; }
  .note.err { color: var(--red); font-style: normal; }


  .detail { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--panel); border: 1px solid var(--line2); border-radius: 10px; overflow: hidden; }
  .insp { padding: 14px 18px; border-bottom: 1px solid var(--line); max-height: 55%; overflow: auto; flex: none; container: insp / inline-size; }
  .hrow { display: flex; align-items: center; gap: 6px; margin-bottom: 8px; min-width: 0; }
  .hrow .sp { flex: 1; }
  .hash { font: 500 11px var(--mono); color: var(--dim); padding: 3px 7px; border-radius: 5px; background: var(--panel); border: 1px solid var(--line2); }
  h2 { font: 600 18px/1.3 var(--display); letter-spacing: -.01em; overflow-wrap: anywhere; }
  .body { margin-top: 6px; color: var(--dim); font-size: 12.5px; line-height: 1.55; white-space: pre-wrap; max-height: 7.8em; overflow: auto; }
  .who { display: flex; align-items: center; gap: 10px; margin-top: 12px; min-width: 0; }
  .wn { min-width: 0; }
  .wn b { display: block; font-weight: 600; font-size: 12.5px; }
  .wn small { display: block; color: var(--faint); font-size: 11.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .spill { display: inline-flex; align-items: center; gap: 5px; font: 500 10px var(--mono); color: var(--dim); }
  .spill i { width: 7px; height: 7px; border-radius: 50%; }
  .kv { display: grid; grid-template-columns: 64px minmax(0, 1fr); gap: 6px 10px; margin-top: 14px; font-size: 12px; color: var(--dim); }
  .kv dt { font: 500 9.5px var(--mono); letter-spacing: .1em; text-transform: uppercase; color: var(--faint); padding-top: 3px; }
  .kv dd { display: flex; flex-wrap: wrap; gap: 4px; align-items: center; min-width: 0; margin: 0; }
  .none { color: var(--faint); }
  .acts { display: flex; align-items: center; gap: 2px; margin-top: 14px; padding: 3px; border: 1px solid var(--line2); border-radius: 8px; background: var(--bg2); }
  .tool { display: flex; align-items: center; gap: 6px; height: 32px; padding: 0 10px; border-radius: 6px; color: var(--ink); font-size: 12.5px; font-weight: 500; white-space: nowrap; }
  .tool:hover:not(:disabled) { background: var(--hover); }
  .tool:disabled { opacity: .4; cursor: default; }
  .tool.on { color: var(--amber); background: var(--amber-soft); }
  .div { width: 1px; height: 18px; background: var(--line2); flex: none; }
  /* A narrow panel keeps the icons; every button still has its name in the tooltip. */
  @container insp (max-width: 550px) {
    .tool { padding: 0 7px; }
    .tl { display: none; }
  }
  .form { margin-top: 12px; }
  .form textarea { width: 100%; background: var(--bg); border: 1px solid var(--line2); border-radius: 8px; padding: 8px 10px; color: var(--ink); font: 12px var(--mono); resize: vertical; }
  .bl { display: block; color: var(--dim); font-size: 12px; margin-bottom: 6px; }
  .bl .mname { margin-top: 3px; font: 12px var(--mono); }
  .mname { width: 100%; height: 30px; background: var(--bg); border: 1px solid var(--line2); border-radius: 7px; padding: 0 10px; color: var(--ink); outline: 0; }
  .mname:focus, .form textarea:focus { border-color: var(--amber-line); box-shadow: 0 0 0 3px var(--amber-soft); }
  .racts { display: flex; justify-content: flex-end; gap: 6px; margin-top: 8px; }

  .dbody { flex: 1; display: flex; flex-direction: column; min-height: 0; background: var(--bg); }
  /* Hidden, not removed: a half-typed reword or branch name survives. */
  .detail.expanded .insp { display: none; }
  .nofiles { padding: 24px 16px; color: var(--faint); font-style: italic; }
  .empty { margin: auto; display: grid; justify-items: center; gap: 6px; text-align: center; color: var(--dim); }
  .empty :global(.ic) { color: var(--faint); margin-bottom: 4px; }
  .empty h3 { font: 600 17px var(--display); letter-spacing: -.01em; color: var(--ink); }
</style>
