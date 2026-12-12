<script lang="ts">
  import type { BranchEntry, RemoteTag, StashScope } from '../ipc';
  import { fuzzyFilter } from '../filter';
  import { t } from '../i18n';
  import { branchColor } from '../settings/custom';
  import { settings } from '../settings/settings.svelte';
  import { onMount } from 'svelte';
  import { registerAction } from '../keymap/actions.svelte';
  import { confirmDialog } from '../stores/confirm.svelte';
  import { integrations } from '../stores/integrations.svelte';
  import { layout } from '../stores/layout.svelte';
  import { menu, type MenuItem } from '../stores/menu.svelte';
  import { repo } from '../stores/repo.svelte';
  import CustomMenu from './CustomMenu.svelte';
  import Icon from './Icon.svelte';
  import type { IconName } from './icons';
  import MidName from './MidName.svelte';
  import RebaseBoard from './RebaseBoard.svelte';

  let filter = $state('');
  const filtering = $derived(filter.trim().length > 0);
  const local = $derived(fuzzyFilter(repo.branches.filter((b) => !b.remote), filter, (b) => b.name));
  const remote = $derived(fuzzyFilter(repo.branches.filter((b) => b.remote), filter, (b) => b.name));
  const fRemotes = $derived(fuzzyFilter(repo.remotes, filter, (r) => r.name));
  const fStashes = $derived(fuzzyFilter(repo.stashes, filter, (s) => s.message));
  const fTags = $derived(fuzzyFilter(repo.tags, filter, (t) => t.name));
  const head = $derived(repo.status?.branch.head ?? null);

  /** Branch folders (`feature/`, `dependabot/cargo/`) the user collapsed; all start open. */
  let shut = $state<Record<string, boolean>>({});
  const isOpen = (k: string) => filtering || !shut[k];
  /** Top-level branches first, then folders A–Z. */
  /** Flat lists (already ordered by activity); a single unnamed group keeps the row markup below unchanged. */
  const localGroups = $derived<[string, BranchEntry[]][]>([['', cap(local, 'local')]]);
  /** Remote branches group by remote (`origin`), keeping their own folders in the label. */
  const remoteGroups = $derived<[string, BranchEntry[]][]>(remote.length ? [['', cap(remote, 'remote')]] : []);
  /** Rows drawn per list. Repositories with thousands of branches or tags would otherwise put every row in the DOM. */
  const ROW_LIMIT = 300;
  let showAll = $state({ local: false, remote: false, tags: false });
  function cap<T>(list: T[], key: keyof typeof showAll): T[] {
    return showAll[key] || list.length <= ROW_LIMIT ? list : list.slice(0, ROW_LIMIT);
  }
  type Tab = 'local' | 'remote' | 'stashes' | 'tags';
  let tab = $state<Tab>('local');
  const TABS: [Tab, string][] = [['local', 'Local'], ['remote', 'Remote'], ['stashes', 'Stashes'], ['tags', 'Tags']];

  // ---- row model: every row is a label, optional badges, a primary action (double-click / Enter)
  //      and one menu (⋯ button / right-click) that holds everything else. ----
  type Badge = { text: string; cls?: string };
  interface Row {
    icon: IconName;
    label: string;
    /** Branch-like names get middle truncation. */
    ref?: boolean;
    /** Text shown instead of `label` (e.g. without the folder the tree already shows). */
    show?: string;
    cur?: boolean;
    depth?: number;
    badges?: Badge[];
    title?: string;
    color?: string;
    disabled?: boolean;
    primary?: () => unknown;
    /** Single click. */
    select?: () => unknown;
    /** Branch name for rows that take part in branch selection (click / arrow keys / space). */
    branch?: string;
    items?: () => MenuItem[];
  }

  /** Where the last row menu opened; a picker that follows a menu item opens there too. */
  let lastAt = { x: 0, y: 0 };

  function openMenu(e: MouseEvent, r: Row, at?: HTMLElement) {
    if (!r.items) return;
    e.preventDefault();
    e.stopPropagation();
    if (at) {
      const b = at.getBoundingClientRect();
      lastAt = { x: b.left, y: b.bottom };
    } else lastAt = { x: e.clientX, y: e.clientY };
    const req = { title: r.label, items: r.items(), at: at ?? { x: e.clientX, y: e.clientY } };
    if (at) menu.toggle(req);
    else menu.open(req);
  }

  const copy = (text: string) => navigator.clipboard?.writeText(text).then(() => repo.notify(t('sb.copied', { text })));

  // ---- branches ----
  async function mergeInto(b: BranchEntry) {
    const into = head ?? 'HEAD';
    const ok = await confirmDialog.ask(t('cf.merge.title'), t('cf.merge.body', { name: b.name, into }), { confirmLabel: t('cf.merge') });
    if (ok) await repo.merge(b.name, 'ff');
  }

  /** Branch whose interactive rebase board is open. */
  let boardOnto = $state<string | null>(null);

  /** `r` on a branch: choose between a simple and an interactive rebase, like lazygit. */
  async function rebaseMenu(name: string) {
    const cur = head ?? 'HEAD';
    const pick = await confirmDialog.choose(t('cf.rebaseMenu.title', { name }), t('cf.rebaseMenu.body', { cur, name }), [t('cf.rebaseMenu.simple'), t('cf.rebaseMenu.interactive')]);
    if (pick === 0) await rebaseOnto(name);
    else if (pick === 1) boardOnto = name;
  }

  async function rebaseOnto(name: string) {
    const cur = head ?? 'HEAD';
    const base = repo.baseMark?.root === repo.root ? repo.baseMark : null;
    if (base) {
      const ok = await confirmDialog.ask(t('cf.rebase.title'), t('cf.rebaseBase.body', { base: base.subject, cur, name }), { confirmLabel: t('cf.rebaseOnto') });
      if (ok) await repo.rebaseOntoBase(name);
      return;
    }
    const ok = await confirmDialog.ask(t('cf.rebase.title'), t('cf.rebase.body', { cur, name }), { confirmLabel: t('cf.rebase') });
    if (ok) await repo.rebase(name);
  }

  async function remove(b: BranchEntry) {
    const ok = await confirmDialog.ask(t('cf.delBranch.title'), t('cf.delBranch.body', { name: b.name }), { confirmLabel: t('cf.delete'), danger: true });
    if (!ok || (await repo.deleteBranch(b.name, false))) return;
    // `git branch -d` refuses unmerged work; offer `-D` instead of leaving the user with a bare error.
    if (!/not fully merged/i.test(repo.error ?? '')) return;
    repo.error = null;
    const force = await confirmDialog.ask(t('cf.forceDelBranch.title'), t('cf.forceDelBranch.body', { name: b.name }), { confirmLabel: t('cf.forceDelete'), danger: true });
    if (force) await repo.deleteBranch(b.name, true);
  }

  async function removeRemoteBranch(name: string) {
    const ok = await confirmDialog.ask(t('cf.delRemoteBranch.title'), t('cf.delRemoteBranch.body', { name }), { confirmLabel: t('cf.delete'), danger: true });
    if (ok) await repo.deleteRemoteBranch(name);
  }

  /** Choose which remote branch `b` tracks. */
  function pickUpstream(b: BranchEntry) {
    const items: MenuItem[] = repo.branches
      .filter((x) => x.remote)
      .map((x): MenuItem => ({ label: x.name, icon: 'cloud', disabled: x.name === b.upstream, run: () => repo.setUpstream(b.name, x.name) }));
    menu.open({ title: t('sb.upstream.pick', { name: b.name }), items, at: lastAt, filter: t('top.branches.find') });
  }

  /** Show a branch's history without checking it out. */
  function viewHistory(name: string) {
    repo.historyBranch = name;
    settings.open = false;
    layout.drawer = false;
  }

  function compareWith(name: string) {
    repo.startCompare(head ?? 'HEAD', name);
    layout.drawer = false;
  }

  function branchBadges(b: BranchEntry): Badge[] {
    if (b.gone) return [{ text: t('sb.gone'), cls: 'red' }];
    const out: Badge[] = [];
    if (b.ahead) out.push({ text: `↑${b.ahead}`, cls: 'up' });
    if (b.behind) out.push({ text: `↓${b.behind}`, cls: 'dn' });
    return out;
  }

  function localRow(b: BranchEntry, depth: number): Row {
    const rebaseTitle = repo.baseMark?.root === repo.root ? t('sb.rebaseOnto.titleBase') : t('sb.rebaseOnto.title');
    return {
      icon: 'branch',
      label: b.name,
      show: depth ? b.name.slice(b.name.lastIndexOf('/') + 1) : b.name,
      ref: true,
      cur: b.current,
      depth,
      badges: branchBadges(b),
      color: branchColor(settings.data.branchColors, b.name),
      title: `${b.name}${b.current ? ` (${t('sb.current')})` : ` — ${t('sb.dblCheckout')}`}\n${b.subject}`,
      primary: b.current ? undefined : () => repo.checkout(b.name),
      select: () => viewHistory(b.name),
      branch: b.name,
      items: () => [
        { label: t('sb.viewHistory'), icon: 'history', run: () => viewHistory(b.name) },
        { label: t('sb.checkout'), icon: 'checkout', kbd: '↵', disabled: b.current, run: () => repo.checkout(b.name) },
        { label: t('sb.merge.title'), icon: 'merge', disabled: b.current, run: () => mergeInto(b) },
        { label: rebaseTitle, icon: 'rebase', disabled: b.current, run: () => rebaseMenu(b.name) },
        { separator: true },
        { label: t('sb.compare'), icon: 'compare', disabled: b.current, run: () => compareWith(b.name) },
        { label: t('sb.copyName'), icon: 'copy', run: () => copy(b.name) },
        { separator: true },
        { label: t('sb.rename.title'), icon: 'pencil', run: () => (renaming = { old: b.name, name: b.name }) },
        { label: t('sb.upstream.set'), icon: 'cloud', run: () => pickUpstream(b) },
        ...(b.upstream ? [{ label: t('sb.upstream.unset', { upstream: b.upstream }), icon: 'cloud' as const, run: () => repo.setUpstream(b.name, null) }] : []),
        { separator: true },
        { label: t('sb.delete.title'), icon: 'trash', danger: true, disabled: b.current, run: () => remove(b) },
        ...(b.upstream && !b.gone ? [{ label: t('sb.delRemoteBranch.title', { upstream: b.upstream }), icon: 'trash' as const, danger: true, disabled: !!repo.syncing, run: () => removeRemoteBranch(b.upstream!) }] : []),
      ],
    };
  }

  function remoteBranchRow(b: BranchEntry, depth: number): Row {
    return {
      icon: 'cloud',
      label: b.name,
      show: depth ? b.name.slice(b.name.indexOf('/') + 1) : b.name,
      ref: true,
      depth,
      title: `${b.name} — ${t('sb.checkoutRemote')}`,
      primary: () => repo.checkout(b.name, true),
      select: () => viewHistory(b.name),
      branch: b.name,
      items: () => [
        { label: t('sb.viewHistory'), icon: 'history', run: () => viewHistory(b.name) },
        { label: t('sb.checkoutRemote'), icon: 'checkout', kbd: '↵', run: () => repo.checkout(b.name, true) },
        { label: t('sb.merge.title'), icon: 'merge', run: () => mergeInto(b) },
        { label: repo.baseMark?.root === repo.root ? t('sb.rebaseOnto.titleBase') : t('sb.rebaseOnto.title'), icon: 'rebase', run: () => rebaseMenu(b.name) },
        { separator: true },
        { label: t('sb.compare'), icon: 'compare', run: () => compareWith(b.name) },
        { label: t('sb.copyName'), icon: 'copy', run: () => copy(b.name) },
        { separator: true },
        { label: t('sb.delRemoteBranch.title', { upstream: b.name }), icon: 'trash', danger: true, disabled: !!repo.syncing, run: () => removeRemoteBranch(b.name) },
      ],
    };
  }

  // ---- new branch / rename ----
  let renaming = $state<{ old: string; name: string } | null>(null);

  async function rename() {
    if (!renaming) return;
    const { old, name } = renaming;
    renaming = null;
    if (name.trim() && name.trim() !== old) await repo.renameBranch(old, name.trim());
  }


  // ---- stashes / tags ----
  let stashing = $state(false);
  let stashMsg = $state('');
  let stashScope = $state<StashScope>('all');
  /** A stash row being renamed, or turned into a branch, in place. */
  let stashEdit = $state<{ index: number; kind: 'rename' | 'branch'; value: string } | null>(null);
  let tagging = $state(false);
  let tagName = $state('');

  async function stash() {
    stashing = false;
    await repo.stashScoped(stashMsg.trim(), stashScope);
    stashMsg = '';
    stashScope = 'all';
  }

  async function finishStashEdit() {
    if (!stashEdit) return;
    const { index, kind, value } = stashEdit;
    stashEdit = null;
    if (!value.trim()) return;
    if (kind === 'rename') await repo.stashRename(index, value.trim());
    else await repo.stashBranch(index, value.trim());
  }

  async function tag() {
    const name = tagName.trim();
    if (!name) return;
    await repo.createTag(name);
    if (!repo.error) {
      tagging = false;
      tagName = '';
    }
  }

  async function dropStash(i: number) {
    const ok = await confirmDialog.ask(t('cf.dropStash.title'), t('cf.dropStash.body', { ref: `stash@{${i}}` }), { confirmLabel: t('cf.drop'), danger: true });
    if (ok) await repo.stashAction(i, 'drop');
  }

  async function removeTag(name: string) {
    const ok = await confirmDialog.ask(t('cf.delTag.title'), t('cf.delTag.body', { name }), { confirmLabel: t('cf.delete'), danger: true });
    if (ok) await repo.deleteTag(name);
  }

  // ---- stack ----
  async function pushStack() {
    const n = repo.stack.filter((b) => b.needs_push).length + 1;
    const ok = await confirmDialog.ask(t('cf.pushStack.title'), t(n === 2 ? 'cf.pushStack.one' : 'cf.pushStack.many', { count: n - 1 }), { confirmLabel: t('cf.pushStack'), danger: true });
    if (ok) await repo.pushStack(true);
  }

  // ---- submodules / worktrees ----
  let addingSm = $state(false);
  let sm = $state({ url: '', path: '' });

  async function addSubmodule() {
    const url = sm.url.trim();
    const path = sm.path.trim();
    if (!url || !path) return;
    if (await repo.addSubmodule(url, path, null)) {
      addingSm = false;
      sm = { url: '', path: '' };
    }
  }

  async function removeSubmodule(path: string) {
    const ok = await confirmDialog.ask(t('cf.rmSub.title'), t('cf.rmSub.body', { path }), { confirmLabel: t('cf.remove'), danger: true });
    if (ok) await repo.removeSubmodule(path);
  }

  /** Open a submodule as its own repository tab. */
  const openSubmodule = (path: string) => repo.root && repo.open(`${repo.root.replace(/[\\/]+$/, '')}/${path}`);

  let addingWt = $state(false);
  let wt = $state({ path: '', branch: '' });

  async function addWorktree() {
    const path = wt.path.trim();
    const branch = wt.branch.trim();
    if (!path || !branch) return;
    // An existing branch is checked out as it is; a new name is created from HEAD.
    const exists = repo.branches.some((b) => !b.remote && b.name === branch);
    if (await repo.addWorktree(path, exists ? branch : null, exists ? null : branch)) {
      addingWt = false;
      wt = { path: '', branch: '' };
    }
  }

  async function removeWorktree(path: string) {
    const ok = await confirmDialog.ask(t('cf.rmWt.title'), t('cf.rmWt.body', { path }), { confirmLabel: t('cf.remove'), danger: true });
    if (ok) await repo.removeWorktree(path, false);
  }

  // ---- remotes ----
  let addingRemote = $state(false);
  let remoteForm = $state({ name: '', url: '' });
  let openRemote = $state<string | null>(null);
  let remoteTags = $state<RemoteTag[] | null>(null);

  async function addRemote() {
    const { name, url } = remoteForm;
    if (!name.trim() || !url.trim()) return;
    if (await repo.addRemote(name.trim(), url.trim())) {
      addingRemote = false;
      remoteForm = { name: '', url: '' };
    }
  }

  async function toggleRemote(name: string) {
    if (openRemote === name) {
      openRemote = null;
      return;
    }
    openRemote = name;
    remoteTags = null;
    const tags = await repo.listRemoteTags(name);
    if (openRemote === name) remoteTags = tags ?? [];
  }

  async function removeRemote(name: string) {
    const ok = await confirmDialog.ask(t('cf.rmRemote.title'), t('cf.rmRemote.body', { name }), { confirmLabel: t('cf.remove'), danger: true });
    if (ok) await repo.removeRemote(name);
  }

  async function deleteRemoteTag(remoteName: string, tag: string) {
    const ok = await confirmDialog.ask(t('cf.delRemoteTag.title'), t('cf.delRemoteTag.body', { tag, remote: remoteName }), { confirmLabel: t('cf.delete'), danger: true });
    if (ok && (await repo.deleteRemoteTag(remoteName, tag))) remoteTags = (remoteTags ?? []).filter((x) => x.name !== tag);
  }

  // ---- branch selection: the selected branch is the one whose history is shown ----
  /** While comparing, a click sets side B and Shift+click sets side A instead of showing that branch's history. */
  function pick(r: Row, e: MouseEvent) {
    if (repo.compare && r.branch) repo.setCompareSide(e.shiftKey ? 'from' : 'to', r.branch);
    else r.select?.();
  }

  /** Visible branch rows, top to bottom (collapsed folders / sections and the filter are already reflected in the DOM). */
  function branchButtons(): HTMLButtonElement[] {
    return [...scrollEl!.querySelectorAll<HTMLButtonElement>('button.item[data-branch]')]
      .filter((el) => el.getClientRects().length > 0 && !el.disabled)
      .sort((a, b) => a.getBoundingClientRect().top - b.getBoundingClientRect().top);
  }

  /** The branch row that has focus, if any. */
  function focusedBranch(): BranchEntry | undefined {
    const el = document.activeElement;
    const name = el instanceof HTMLElement && scrollEl?.contains(el) ? el.dataset.branch : undefined;
    return name ? repo.branches.find((b) => b.name === name) : undefined;
  }

  /** Select the row `to` picks from the visible list; selecting shows that branch's history, as a click does. */
  function moveBranch(to: (list: HTMLButtonElement[], i: number) => HTMLButtonElement | undefined) {
    const list = branchButtons();
    const next = to(list, list.indexOf(document.activeElement as HTMLButtonElement));
    if (!next) return;
    next.focus();
    next.click();
  }

  const branchAction = (id: string, title: string, keys: string[], run: (b: BranchEntry) => unknown, o: { hint?: string; hidden?: boolean; local?: boolean; notCurrent?: boolean } = {}) =>
    registerAction({
      id: `branches.${id}`,
      title: `Branches: ${title}`,
      keys,
      context: 'branches',
      hint: o.hint,
      hidden: o.hidden,
      enabled: () => {
        const b = focusedBranch();
        return !!b && !(o.local && b.remote) && !(o.notCurrent && b.current);
      },
      run: () => {
        const b = focusedBranch();
        if (b) void run(b);
      },
    });

  onMount(() => {
    const offs = [
      branchAction('next', 'select next branch', ['arrowdown', 'j'], () => moveBranch((l, i) => l[i + 1]), { hidden: true }),
      branchAction('prev', 'select previous branch', ['arrowup', 'k'], () => moveBranch((l, i) => l[i - 1]), { hidden: true }),
      branchAction('first', 'select first branch', ['home'], () => moveBranch((l) => l[0]), { hidden: true }),
      branchAction('last', 'select last branch', ['end'], () => moveBranch((l) => l[l.length - 1]), { hidden: true }),
      branchAction('checkout', 'check out the selected branch', ['space'], (b) => repo.checkout(b.name, b.remote), { hint: 'checkout', notCurrent: true }),
      registerAction({ id: 'branches.previous', title: 'Branches: switch to the previous branch', keys: ['-'], context: 'branches', hint: 'previous', enabled: () => !!repo.root, run: () => repo.checkoutPrevious() }),
      branchAction('new', 'new branch', ['n'], () => layout.requestNewBranch(), { hint: 'new' }),
      branchAction('merge', 'merge the selected branch into the current one', ['M'], mergeInto, { hint: 'merge', notCurrent: true }),
      branchAction('rebase', 'rebase the current branch onto the selected one', ['r'], (b) => rebaseMenu(b.name), { hint: 'rebase', notCurrent: true }),
      branchAction('rename', 'rename the selected branch', ['R'], (b) => (renaming = { old: b.name, name: b.name }), { hint: 'rename', local: true }),
      branchAction('delete', 'delete the selected branch', ['d'], remove, { hint: 'delete', local: true, notCurrent: true }),
      branchAction('compare', 'compare the selected branch with the current one', ['c'], (b) => compareWith(b.name), { notCurrent: true }),
      branchAction('copy', 'copy the branch name', ['y'], (b) => copy(b.name)),
    ];
    return () => offs.forEach((o) => o());
  });

  let scrollEl: HTMLElement | undefined = $state();

  function onKey(e: KeyboardEvent, ok: () => void, cancel: () => void) {
    if (e.key === 'Enter') ok();
    if (e.key === 'Escape') cancel();
  }


</script>

{#snippet row(r: Row)}
  <div class="srow" class:cur={r.cur} class:sel={!!r.branch && (repo.compare ? r.branch === repo.compare.from || r.branch === repo.compare.to : r.branch === (repo.historyBranch ?? head))} class:dis={r.disabled} style:--d={r.depth ?? 0} title={r.title ?? r.label} role="presentation" oncontextmenu={(e) => openMenu(e, r)} ondblclick={() => !r.disabled && r.primary?.()}>
    <button class="item" class:near={!!r.branch} data-branch={r.branch} disabled={r.disabled} onclick={(e) => pick(r, e)} onkeydown={(e) => e.key === 'Enter' && r.primary?.()} aria-label={r.label}>
      <span class="lead">{#if r.cur}<i class="dot"></i>{:else}<Icon name={r.icon} size={14} />{/if}</span>
      <span class="nm" style:color={r.color}>{#if r.ref}<MidName name={r.show ?? r.label} />{:else}{r.label}{/if}</span>
      {#if repo.compare && r.branch && (r.branch === repo.compare.from || r.branch === repo.compare.to)}<span class="ab">{#if r.branch === repo.compare.from}<i class="a">A</i>{/if}{#if r.branch === repo.compare.to}<i class="b">B</i>{/if}</span>{/if}
      {#if r.badges?.length}<span class="meta">{#each r.badges as bd}<span class={bd.cls}>{bd.text}</span>{/each}</span>{/if}
    </button>
    {#if r.items}
      <button class="more" aria-haspopup="menu" aria-label={t('sb.actionsFor', { name: r.label })} title={t('sb.actions')} onclick={(e) => openMenu(e, r, e.currentTarget as HTMLElement)}><Icon name="more" size={14} /></button>
    {/if}
  </div>
{/snippet}

{#snippet folder(k: string, n: number, hasCur: boolean)}
  <button class="srow fold" class:curfold={hasCur && !isOpen(k)} title="{k}/" aria-expanded={isOpen(k)} onclick={() => (shut[k] = !shut[k])}>
    <span class="lead"><Icon name="chev" size={12} class={isOpen(k) ? 'tw' : 'tw shut'} /></span>
    <span class="nm">{k}</span><span class="meta">{n}</span>
  </button>
{/snippet}

{#snippet addRow(label: string, onclick: () => void, disabled = false)}
  <button class="srow addrow" {disabled} {onclick}><span class="lead"><Icon name="plus" size={14} /></span><span class="nm">{label}</span></button>
{/snippet}

{#snippet moreRow(total: number, key: keyof typeof showAll)}
  {#if !showAll[key] && total > ROW_LIMIT}
    <button class="srow addrow" onclick={() => (showAll[key] = true)}><span class="nm">{t('sb.showAll', { n: total })}</span></button>
  {/if}
{/snippet}

{#snippet summary(label: string, count: number | null, onadd?: () => void)}
  <summary>
    <Icon name="chev" size={12} class="tw" />{label}{#if count}<span class="cnt">{count}</span>{/if}
    {#if onadd}<span class="sp"></span><button class="ib xs add" aria-label={t('sb.add')} title={t('sb.add')} onclick={(e) => { e.preventDefault(); onadd(); }}><Icon name="plus" size={13} /></button>{/if}
  </summary>
{/snippet}

<aside class="side" aria-label={t('sb.nav')}>
  {#if repo.status}
    <label class="field sfilter"><Icon name="search" size={14} /><input data-filter bind:value={filter} onkeydown={(e) => { if (e.key === 'Escape') { filter = ''; e.currentTarget.blur(); } }} placeholder={t('sb.filter')} aria-label={t('sb.filter.aria')} /><kbd>/</kbd></label>
    <div class="cmdrow"><CustomMenu context="branches" selection={{ branch: head ?? undefined }} /></div>
  {/if}
  {#if repo.status}
    <div class="seg tabs" role="tablist" aria-label="Branch lists">
      {#each TABS as [id, label] (id)}
        <button role="tab" aria-selected={tab === id} class:on={tab === id} onclick={() => (tab = id)}>{label}{#if id === 'local'}<span class="cnt">{local.length}</span>{:else if id === 'remote'}<span class="cnt">{remote.length}</span>{:else if id === 'stashes' && repo.stashes.length}<span class="cnt">{repo.stashes.length}</span>{/if}</button>
      {/each}
    </div>
  {/if}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="scroll" bind:this={scrollEl}>

  <details open data-sec="branches" data-ctx="branches" hidden={tab !== 'local'}>
    {@render summary(t('sb.branches'), local.length, repo.status ? () => layout.requestNewBranch() : undefined)}
    {#if !repo.status}
      <div class="srow empty">{t('sb.noRepo')}</div>
    {:else}
      {#each localGroups as [k, list] (k)}
        {#if k}{@render folder(k, list.length, list.some((b) => b.current))}{/if}
        {#if !k || isOpen(k)}
          {#each list as b (b.name)}
            {#if renaming?.old === b.name}
              <!-- svelte-ignore a11y_autofocus -->
              <input class="newname" bind:value={renaming.name} onkeydown={(e) => onKey(e, () => void rename(), () => (renaming = null))} onblur={() => (renaming = null)} aria-label={t('sb.rename.aria', { name: b.name })} autofocus />
            {:else}
              {@render row(localRow(b, k ? 1 : 0))}
            {/if}
          {/each}
        {/if}
      {/each}
      {@render moreRow(local.length, 'local')}
      {#if head === null}<div class="srow empty">{t('sb.detached')}</div>{/if}
      {@render addRow(t('sb.newBranch'), () => layout.requestNewBranch())}
    {/if}
  </details>

  <details open data-sec="remotes" data-ctx="branches" hidden={tab !== 'remote'}>
    {@render summary(t('sb.remotes'), repo.remotes.length, repo.status ? () => (addingRemote = true) : undefined)}
    {#each remoteGroups as [k, list] (k)}
      {#if k}{@render folder(k, list.length, false)}{/if}
      {#if !k || isOpen(k)}
        {#each list as b (b.name)}{@render row(remoteBranchRow(b, k ? 1 : 0))}{/each}
      {/if}
    {:else}
      <div class="srow empty">{t('sb.noRemoteBranches')}</div>
    {/each}
    {@render moreRow(remote.length, 'remote')}
    {#each fRemotes as r (r.name)}
      {@render row({
        icon: 'cloud',
        label: r.name,
        badges: [{ text: r.fetch_url.replace(/^[a-z+]+:\/\//, '').replace(/^[^@]*@/, '') }],
        title: t('sb.remoteTags.title', { url: r.fetch_url }),
        primary: () => toggleRemote(r.name),
        items: () => [
          { label: t('sb.fetch.title'), icon: 'refresh', disabled: !!repo.syncing, run: () => repo.fetchRemote(r.name) },
          { label: openRemote === r.name ? t('sb.hideTags') : t('sb.showTags'), icon: 'tag', run: () => toggleRemote(r.name) },
          { label: t('sb.copyUrl'), icon: 'copy', run: () => copy(r.fetch_url) },
          { separator: true },
          { label: t('sb.removeRemote.title'), icon: 'trash', danger: true, run: () => removeRemote(r.name) },
        ],
      })}
      {#if openRemote === r.name}
        <div class="srow empty" style:--d={1}>{remoteTags === null ? t('sb.tagsLoading') : remoteTags.length ? t('sb.tagsRemote') : t('sb.tagsNone')}</div>
        {#each remoteTags ?? [] as tg (tg.name)}
          {@render row({ icon: 'tag', label: tg.name, depth: 1, title: tg.oid, items: () => [{ label: t('sb.delRemoteTag.title'), icon: 'trash', danger: true, run: () => deleteRemoteTag(r.name, tg.name) }] })}
        {/each}
      {/if}
    {/each}
    {#if addingRemote}
      <!-- svelte-ignore a11y_autofocus -->
      <input class="newname" bind:value={remoteForm.name} onkeydown={(e) => onKey(e, () => void addRemote(), () => (addingRemote = false))} placeholder={t('sb.remoteName.ph')} aria-label={t('sb.remoteName.aria')} autofocus />
      <input class="newname" bind:value={remoteForm.url} onkeydown={(e) => onKey(e, () => void addRemote(), () => (addingRemote = false))} placeholder={t('sb.remoteUrl.ph')} aria-label={t('sb.remoteUrl.aria')} />
    {:else if repo.status}
      {@render addRow(t('sb.addRemote'), () => (addingRemote = true))}
    {/if}
  </details>

  <details open data-sec="stashes" hidden={tab !== 'stashes'}>
    {@render summary(t('sb.stashes'), repo.stashes.length, repo.status?.entries.length ? () => (stashing = true) : undefined)}
    {#each fStashes as st (st.index)}
      {#if stashEdit?.index === st.index}
        <!-- svelte-ignore a11y_autofocus -->
        <input class="newname" bind:value={stashEdit.value} onkeydown={(e) => onKey(e, () => void finishStashEdit(), () => (stashEdit = null))} onblur={() => (stashEdit = null)} placeholder={stashEdit.kind === 'rename' ? t('sb.stash.rename.ph') : t('sb.stash.branch.ph')} aria-label={stashEdit.kind === 'rename' ? t('sb.stash.rename.aria') : t('sb.stash.branch.aria')} autofocus />
      {:else}
      {@render row({
        icon: 'stash',
        label: st.message,
        badges: [{ text: `@{${st.index}}` }],
        title: t('sb.stash.apply', { message: st.message }),
        primary: () => repo.stashAction(st.index, 'apply'),
        items: () => [
          { label: t('sb.stash.applyItem'), icon: 'checkout', kbd: '↵', run: () => repo.stashAction(st.index, 'apply') },
          { label: t('sb.stash.pop.title'), icon: 'pull', run: () => repo.stashAction(st.index, 'pop') },
          { separator: true },
          { label: t('sb.stash.rename.title'), icon: 'pencil', run: () => (stashEdit = { index: st.index, kind: 'rename', value: st.message.replace(/^(WIP on|On) [^:]*: /, '') }) },
          { label: t('sb.stash.branch.title'), icon: 'branch', run: () => (stashEdit = { index: st.index, kind: 'branch', value: '' }) },
          { separator: true },
          { label: t('sb.stash.drop.title'), icon: 'trash', danger: true, run: () => dropStash(st.index) },
        ],
      })}
      {/if}
    {/each}
    {#if repo.status}
      {#if stashing}
        <!-- svelte-ignore a11y_autofocus -->
        <input class="newname" bind:value={stashMsg} onkeydown={(e) => onKey(e, () => void stash(), () => (stashing = false))} placeholder={t('sb.stash.ph')} aria-label={t('sb.stash.aria')} autofocus />
        <select class="newname" bind:value={stashScope} aria-label={t('sb.stash.scope.aria')}>
          <option value="all">{t('sb.stash.scope.all')}</option>
          <option value="tracked">{t('sb.stash.scope.tracked')}</option>
          <option value="staged">{t('sb.stash.scope.staged')}</option>
          <option value="keep-index">{t('sb.stash.scope.keepIndex')}</option>
        </select>
      {:else}
        {@render addRow(t('sb.stash.add'), () => (stashing = true), !repo.status.entries.length)}
      {/if}
    {/if}
  </details>

  <details open data-sec="tags" hidden={tab !== 'tags'}>
    {@render summary(t('sb.tags'), repo.tags.length, repo.status ? () => (tagging = true) : undefined)}
    {#each cap(fTags, 'tags') as tg (tg.name)}
      {@render row({
        icon: 'tag',
        label: tg.name,
        badges: tg.annotated ? [{ text: t('sb.annotated') }] : [],
        title: tg.subject || tg.oid,
        items: () => [
          ...(repo.defaultRemote ? [{ label: t('sb.pushTag.title', { remote: repo.defaultRemote }), icon: 'push' as const, disabled: !!repo.syncing, run: () => repo.pushTag(repo.defaultRemote!, tg.name) }] : []),
          { label: t('sb.copyName'), icon: 'copy', run: () => copy(tg.name) },
          { separator: true },
          { label: t('sb.delTag.title'), icon: 'trash', danger: true, run: () => removeTag(tg.name) },
        ],
      })}
    {/each}
    {@render moreRow(fTags.length, 'tags')}
    {#if repo.status}
      {#if tagging}
        <!-- svelte-ignore a11y_autofocus -->
        <input class="newname" bind:value={tagName} onkeydown={(e) => onKey(e, () => void tag(), () => (tagging = false))} placeholder={t('sb.tag.ph')} aria-label={t('sb.tag.aria')} autofocus />
      {:else}
        {@render addRow(t('sb.tag.add'), () => (tagging = true))}
      {/if}
    {/if}
  </details>

  <details open={repo.stack.length > 0 || undefined} data-sec="stack">
    {@render summary(t('sb.stack'), repo.stack.length)}
    {#each repo.stack as b (b.name)}
      {@render row({
        icon: 'branch',
        label: b.name,
        ref: true,
        badges: b.needs_push ? [{ text: t('sb.unpushed'), cls: 'up' }] : [],
        title: `${b.name} — ${t('sb.dblCheckout')}\n${b.subject}`,
        primary: () => repo.checkout(b.name),
        items: () => [{ label: t('sb.checkout'), icon: 'checkout', kbd: '↵', run: () => repo.checkout(b.name) }],
      })}
    {:else}
      <div class="srow empty">{t('sb.stackEmpty')}</div>
    {/each}
    {#if repo.stack.length}
      {@render addRow(t('sb.pushStack'), pushStack, !!repo.syncing || repo.stack.every((b) => !b.upstream))}
    {/if}
  </details>

  <details open={repo.worktrees.length > 1 || undefined} data-sec="worktrees">
    {@render summary(t('sb.worktrees'), repo.worktrees.length > 1 ? repo.worktrees.length : null, repo.status ? () => (addingWt = true) : undefined)}
    {#each repo.worktrees as w (w.path)}
      {@render row({
        icon: 'folder',
        label: w.path.split(/[\\/]/).pop() ?? w.path,
        cur: w.current,
        badges: [{ text: w.branch ?? t('sb.wt.detached') }, ...(w.prunable ? [{ text: t('sb.wt.missing'), cls: 'red' }] : [])],
        title: w.path,
        primary: w.current ? undefined : () => repo.open(w.path),
        items: () => [
          { label: t('sb.wt.open'), icon: 'folderOpen', kbd: '↵', disabled: w.current, run: () => repo.open(w.path) },
          { label: t('sb.copyPath'), icon: 'copy', run: () => copy(w.path) },
          { separator: true },
          { label: t('sb.wt.remove.title'), icon: 'trash', danger: true, disabled: w.current || w === repo.worktrees[0], run: () => removeWorktree(w.path) },
        ],
      })}
    {/each}
    {#if repo.status}
      {#if addingWt}
        <form onsubmit={(e) => { e.preventDefault(); void addWorktree(); }}>
          <!-- svelte-ignore a11y_autofocus -->
          <input class="newname" bind:value={wt.path} placeholder={t('sb.wt.folder.ph')} aria-label={t('sb.wt.folder.aria')} autofocus />
          <input class="newname" bind:value={wt.branch} placeholder={t('sb.wt.branch.ph')} aria-label={t('sb.wt.branch.aria')} />
          <div class="formacts">
            <button type="button" class="btn sm" onclick={() => (addingWt = false)}>{t('sb.cancel')}</button>
            <button type="submit" class="btn sm pri" disabled={!wt.path.trim() || !wt.branch.trim()}>{t('sb.add')}</button>
          </div>
        </form>
      {:else}
        {@render addRow(t('sb.wt.add'), () => (addingWt = true))}
      {/if}
    {/if}
  </details>

  <details open={repo.submodules.length > 0 || undefined} data-sec="submodules">
    {@render summary(t('sb.submodules'), repo.submodules.length, repo.status ? () => (addingSm = true) : undefined)}
    {#each repo.submodules as m (m.path)}
      {@render row({
        icon: 'box',
        label: m.path,
        badges: [...(m.state !== 'clean' ? [{ text: m.state, cls: m.state === 'conflict' ? 'red' : '' }] : []), ...(m.dirty ? [{ text: t('sb.sm.dirty'), cls: 'up' }] : [])],
        title: `${m.url}${m.describe ? ` — ${m.describe}` : ''}`,
        primary: m.state === 'uninitialized' ? undefined : () => openSubmodule(m.path),
        items: () => [
          { label: t('sb.sm.open'), icon: 'folderOpen', kbd: '↵', disabled: m.state === 'uninitialized', run: () => openSubmodule(m.path) },
          { label: m.state === 'uninitialized' ? t('sb.sm.init.title') : t('sb.sm.checkout.title'), icon: 'refresh', disabled: !!repo.syncing, run: () => repo.updateSubmodules(m.path, false) },
          { label: t('sb.sm.remote.title'), icon: 'pull', disabled: !!repo.syncing || m.state === 'uninitialized', run: () => repo.updateSubmodules(m.path, true) },
          { separator: true },
          { label: t('sb.sm.remove.title'), icon: 'trash', danger: true, run: () => removeSubmodule(m.path) },
        ],
      })}
    {:else}
      <div class="srow empty">{t('sb.sm.none')}</div>
    {/each}
    {#if repo.submodules.length}
      {@render addRow(t('sb.sm.updateAll'), () => repo.updateSubmodules(null, false), !!repo.syncing)}
    {/if}
    {#if repo.status}
      {#if addingSm}
        <form onsubmit={(e) => { e.preventDefault(); void addSubmodule(); }}>
          <!-- svelte-ignore a11y_autofocus -->
          <input class="newname" bind:value={sm.url} placeholder={t('sb.sm.url.ph')} aria-label={t('sb.sm.url.aria')} autofocus />
          <input class="newname" bind:value={sm.path} placeholder={t('sb.sm.path.ph')} aria-label={t('sb.sm.path.aria')} />
          <div class="formacts">
            <button type="button" class="btn sm" onclick={() => (addingSm = false)}>{t('sb.cancel')}</button>
            <button type="submit" class="btn sm pri" disabled={!sm.url.trim() || !sm.path.trim()}>{t('sb.add')}</button>
          </div>
        </form>
      {:else}
        {@render addRow(t('sb.sm.add'), () => (addingSm = true))}
      {/if}
    {/if}
  </details>

  {#if repo.recent.length}
    <details open data-sec="recent">
      {@render summary(t('sb.recent'), null)}
      {#each repo.recent as r}
        <button class="srow" title={r} onclick={() => repo.open(r)}><span class="lead"><Icon name="folder" size={14} /></span><span class="nm">{r.split(/[\\/]/).pop()}</span></button>
      {/each}
    </details>
  {/if}

  </div>
</aside>

{#if boardOnto}<RebaseBoard onto={boardOnto} onclose={() => (boardOnto = null)} />{/if}

<style>
  .side { position: relative; display: flex; flex-direction: column; border: 1px solid var(--line2); border-radius: 10px; overflow: hidden; background: var(--panel); min-height: 0; }
  .scroll { flex: 1; min-height: 0; overflow: auto; display: flex; flex-direction: column; padding-bottom: 12px; }
  .sfilter { margin: 10px 12px 6px; flex: none; }
  .sfilter kbd { margin-left: auto; }
  .cmdrow { padding: 0 12px 6px; }
  .cmdrow:empty { display: none; }
  details { padding: 2px 0; }
  details > summary { display: none; }
  .tabs { margin: 0 12px 6px; flex: none; }
  .tabs > button { flex: 1; justify-content: center; }
  .tabs .cnt { background: none; padding: 0; color: var(--faint); }
  details[hidden] { display: none; }
  summary { list-style: none; cursor: pointer; display: flex; align-items: center; gap: 8px; height: 32px; padding: 0 10px 0 12px; font: 600 12px var(--ui); letter-spacing: 0; color: var(--ink); user-select: none; }
  summary::-webkit-details-marker { display: none; }
  summary:hover { color: var(--dim); }
  summary :global(.tw) { transition: transform .15s; transform: rotate(-90deg); }
  details[open] > summary :global(.tw) { transform: none; }
  summary .cnt { background: none; padding: 0; letter-spacing: 0; }
  summary .sp { flex: 1; }
  summary .add { opacity: 0; }
  summary:hover .add, summary .add:focus-visible { opacity: 1; }

  /* One row shape for every section. --d indents rows inside a folder. */
  .srow { position: relative; display: flex; align-items: center; gap: 8px; width: calc(100% - 12px); height: 28px; margin: 0 6px; padding: 0 6px 0 calc(10px + var(--d, 0) * 16px); border-radius: 6px; color: var(--dim); text-align: left; }
  .srow:hover { background: var(--hover); color: var(--ink); }
  .srow.cur { color: var(--ink); background: var(--sel); }
  .srow { border-radius: 6px; }
  .srow.cur .nm { font-weight: 600; }
  .srow.sel { color: var(--ink); background: var(--hover); }
  .srow.sel.cur { background: var(--sel); }
  .srow > .item { display: flex; align-items: center; gap: 8px; flex: 1; min-width: 0; height: 100%; text-align: left; color: inherit; }
  .srow > .item:focus-visible { outline: 0; }
  .srow:has(> .item:focus-visible) { box-shadow: inset 0 0 0 2px var(--amber-line); }
  .lead { width: 16px; display: grid; place-items: center; color: var(--faint); flex: none; }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--amber); box-shadow: 0 0 0 3px var(--amber-soft); }
  .nm { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ab { display: flex; gap: 3px; flex: none; }
  .ab i { font: 700 9.5px var(--mono); font-style: normal; width: 16px; height: 16px; border-radius: 5px; display: grid; place-items: center; }
  .ab .a { background: var(--cyan); color: #04141c; }
  .ab .b { background: var(--amber); color: var(--on-amber); }
  .meta { display: flex; gap: 5px; align-items: center; flex: none; max-width: 45%; overflow: hidden; font: 500 10px var(--mono); color: var(--faint); white-space: nowrap; }
  .meta span { overflow: hidden; text-overflow: ellipsis; }
  /* Branch rows: sync badges sit right after the name (slightly larger) instead of at the far edge. */
  .item.near .nm { flex: 0 1 auto; }
  .item.near .meta { margin-right: auto; font-size: 11.5px; font-weight: 600; gap: 6px; }
  .meta .up { color: var(--amber); } .meta .dn { color: var(--cyan); } .meta .red { color: var(--red); }
  /* Hover swaps the badges for the row's single ⋯ menu button. */
  .more { display: none; width: 22px; height: 22px; padding: 0; place-items: center; flex: none; border-radius: 5px; color: var(--dim); }
  .more:hover { background: var(--hover); color: var(--ink); }
  .srow:hover .more, .more:focus-visible { display: grid; }
  .srow:has(.more):hover .item:not(.near) .meta { display: none; }
  .srow.fold { color: var(--faint); font: 400 11px var(--mono); }
  .srow.fold .meta { font-size: 10px; }
  .fold :global(.tw) { transition: transform .15s; }
  .fold :global(.tw.shut) { transform: rotate(-90deg); }
  .curfold .nm::after { content: ""; display: inline-block; width: 6px; height: 6px; border-radius: 50%; background: var(--amber); margin-left: 7px; vertical-align: middle; }
  .srow.empty { color: var(--faint); font-style: italic; }
  .srow.empty:hover { background: none; }
  .addrow { color: var(--faint); }
  .addrow:hover { color: var(--amber); }
  .addrow:disabled { opacity: .45; pointer-events: none; }
  .newname { display: block; margin: 4px 12px; width: calc(100% - 24px); height: 28px; background: var(--bg); border: 1px solid var(--amber-line); border-radius: 6px; padding: 0 9px; outline: 0; box-shadow: 0 0 0 3px var(--amber-soft); }
  .formacts { display: flex; justify-content: flex-end; gap: 6px; margin: 4px 12px; }
</style>
