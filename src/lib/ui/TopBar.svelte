<script lang="ts">
  import { onMount } from 'svelte';
  import { flip } from 'svelte/animate';
  import { t } from '../i18n';
  import { settings } from '../settings/settings.svelte';
  import { integrations } from '../stores/integrations.svelte';
  import { pulls } from '../stores/pulls.svelte';
  import { layout } from '../stores/layout.svelte';
  import { workspace } from '../stores/workspace.svelte';
  import { menu, type MenuItem } from '../stores/menu.svelte';
  import { repo } from '../stores/repo.svelte';
  import { ipc } from '../ipc';
  import Icon from './Icon.svelte';
  import MidName from './MidName.svelte';
  import Spinner from './Spinner.svelte';

  let maximized = $state(false);
  /** Native window handle; null in the browser dev mock, where the caption buttons are hidden. */
  let win: import('@tauri-apps/api/window').Window | null = $state(null);

  onMount(() => {
    let off: (() => void) | undefined;
    (async () => {
      try {
        const { getCurrentWindow } = await import('@tauri-apps/api/window');
        const w = getCurrentWindow();
        maximized = await w.isMaximized();
        off = await w.onResized(async () => (maximized = await w.isMaximized()));
        win = w;
      } catch { /* not running inside Tauri */ }
    })();
    return () => off?.();
  });

  let { onpalette }: { onpalette: () => void } = $props();

  const PROVIDERS: Record<string, string> = { github: 'GitHub', gitlab: 'GitLab', bitbucket: 'Bitbucket', azure: 'Azure DevOps', gitea: 'Gitea' };
  const b = $derived(repo.status?.branch);
  const label = (root: string) => root.split(/[\\/]/).filter(Boolean).pop() ?? root;
  const branchLabel = $derived(b ? (b.head ?? `${t('top.detached')} ${b.oid?.slice(0, 7) ?? ''}`.trim()) : '');
  const pr = $derived(integrations.pr && integrations.pr.branch === b?.head ? integrations.pr.prs?.[0] : undefined);

  /** Open this branch's own pull request page; the list of all pull requests only if that fails. */
  async function openPr() {
    if (!pr || !repo.root) return;
    try {
      await ipc.openPullRequest(repo.root, pr.url);
      repo.error = null;
    } catch {
      await integrations.openLink('prs');
    }
  }

  /** Root of the tab being dragged to a new position, once the pointer has moved far enough to mean it. */
  let dragging = $state<string | null>(null);
  let strip: HTMLElement;

  // Pointer events, not HTML drag-and-drop: Tauri's file-drop handler swallows the latter on Windows.
  // Listeners sit on the window because reordering moves the tab in the DOM, which drops pointer capture.
  function startTabDrag(e: PointerEvent, root: string) {
    if (e.button !== 0) return;
    const startX = e.clientX;
    const move = (ev: PointerEvent) => {
      if (!(ev.buttons & 1)) return stop();
      if (!dragging) {
        if (Math.abs(ev.clientX - startX) < 5) return;
        dragging = root;
        void repo.activate(root);
      }
      // Layout offsets rather than client rects, so a tab still sliding into place does not count as there.
      const x = ev.clientX - strip.getBoundingClientRect().left;
      const tabs = [...strip.querySelectorAll<HTMLElement>('.rt')];
      repo.moveTab(root, tabs.filter((el, i) => repo.tabs[i] !== root && el.offsetLeft + el.offsetWidth / 2 < x).length);
    };
    const stop = () => {
      dragging = null;
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', stop);
      window.removeEventListener('pointercancel', stop);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', stop);
    window.addEventListener('pointercancel', stop);
  }

  function branchMenu(e: MouseEvent) {
    const local = repo.branches.filter((x) => !x.remote);
    const remote = repo.branches.filter((x) => x.remote);
    const items: MenuItem[] = [
      { header: t('top.branches.local') },
      ...local.map((x): MenuItem => ({ label: x.name, icon: x.current ? 'check' : 'branch', disabled: x.current, run: () => repo.checkout(x.name) })),
      { separator: true },
      { label: t('top.branches.new'), icon: 'plus', run: () => layout.requestNewBranch() },
      { label: t('top.branches.previous'), icon: 'checkout', run: () => repo.checkoutPrevious() },
    ];
    if (remote.length) items.push({ header: t('top.branches.remote') }, ...remote.map((x): MenuItem => ({ label: x.name, icon: 'cloud', run: () => repo.checkout(x.name, true) })));
    menu.toggle({ at: e.currentTarget as HTMLElement, items, filter: t('top.branches.find') });
  }

  /** Brand-icon menu: every open repository with its branch; picking one switches to that tab. */
  function reposMenu(e: MouseEvent) {
    menu.toggle({
      at: e.currentTarget as HTMLElement,
      grow: true,
      items: [
        { header: t('top.repos') },
        ...(repo.tabs.length
          ? repo.tabs.map((r): MenuItem => {
              const br = repo.branchOf(r);
              return { label: br ? `${label(r)} · ${br}` : label(r), title: r, icon: r === repo.root ? 'check' : 'folder', run: () => repo.activate(r) };
            })
          : [{ label: t('top.noOpenRepos'), disabled: true, run: () => {} } as MenuItem]),
      ],
    });
  }

  /** New-tab menu: recent folders (those not already open), then a native folder picker. */
  function openMenu(e: MouseEvent) {
    const recent = repo.recent.filter((r) => !repo.tabs.includes(r));
    menu.toggle({
      at: e.currentTarget as HTMLElement,
      width: 320,
      items: [
        { header: t('top.recent') },
        ...(recent.length
          ? recent.map((r): MenuItem => ({ label: label(r), title: r, icon: 'folder', run: () => repo.open(r) }))
          : [{ label: t('top.noRecent'), disabled: true, run: () => {} } as MenuItem]),
        { separator: true },
        { label: t('top.openFolder'), icon: 'folderOpen', kbd: 'Ctrl O', run: () => repo.pickAndOpen() },
      ],
    });
  }

  function showPulls(show: boolean) {
    settings.open = false;
    layout.prs = show;
  }

  /** Hosting links; loaded on first open since resolving the provider can take a moment. */
  function hostItems(): MenuItem[] {
    const h = integrations.hosting;
    const usable = !!h && !h.error;
    const provider = PROVIDERS[h?.provider ?? ''] ?? '';
    const branch = b?.head ?? null;
    const items: MenuItem[] = [{ header: h?.error ? t('host.none') : provider || t('host.menu') }];
    if (pr) items.push({ label: t('host.pr', { number: pr.number, state: pr.draft ? 'DRAFT' : pr.state }), icon: 'pr', run: openPr });
    items.push(
      { label: t('host.create', { branch: branch ?? '…' }), icon: 'pr', disabled: !usable || !branch, run: () => integrations.openLink('create_pr') },
      { label: t('host.list'), icon: 'external', disabled: !usable, run: () => integrations.openLink('prs') },
      { label: t('host.branch', { branch: branch ?? '…', provider }), icon: 'branch', disabled: !usable || !branch, run: () => integrations.openLink('branch') },
      { label: t('host.repo', { provider }), icon: 'external', disabled: !usable, run: () => integrations.openLink('repo') },
      { label: t('host.copy'), icon: 'link', disabled: !usable, run: () => integrations.copyPrLink() },
    );
    return items;
  }

  async function hostMenu(e: MouseEvent) {
    const at = e.currentTarget as HTMLElement;
    if (menu.current?.at === at) return menu.close();
    await integrations.loadHosting();
    menu.open({ at, items: hostItems() });
  }

  /** Narrow windows: secondary toolbar actions collapse into one overflow menu. */
  async function moreMenu(e: MouseEvent) {
    const at = e.currentTarget as HTMLElement;
    if (menu.current?.at === at) return menu.close();
    await integrations.loadHosting();
    menu.open({
      at,
      items: [
        { label: repo.undoState.undo ? `${t('top.undo')}: ${repo.undoState.undo}` : t('top.nothingToUndo'), icon: 'undo', kbd: 'z', disabled: repo.busy || !repo.undoState.undo, run: () => repo.undo() },
        { label: repo.undoState.redo ? `${t('top.redo')}: ${repo.undoState.redo}` : t('top.nothingToRedo'), icon: 'redo', kbd: 'Z', disabled: repo.busy || !repo.undoState.redo, run: () => repo.redo() },
        { separator: true },
        ...hostItems(),
        { separator: true },
        { label: t('top.log'), icon: 'terminal', kbd: 'Ctrl J', run: () => settings.update({ showCommandLog: !settings.data.showCommandLog }) },
        { label: t('top.settingsItem'), icon: 'gear', kbd: 'Ctrl ,', run: () => (settings.open = !settings.open) },
      ],
    });
  }
</script>

<div class="top">
  <header class="titlebar" data-tauri-drag-region>
    <div class="brand" data-tauri-drag-region>
      <button class="brandbtn" aria-haspopup="menu" aria-label={t('top.switchRepo')} title={t('top.switchRepo')} onclick={reposMenu}>
      <svg viewBox="0 0 28 28" fill="none" aria-hidden="true"><circle cx="6" cy="22" r="3" stroke="currentColor" stroke-width="2"/><circle cx="22" cy="6" r="3" fill="var(--amber)"/><circle cx="22" cy="22" r="3" stroke="currentColor" stroke-width="2"/><path d="M6 19V13Q6 8 11 8H19M6 13Q6 22 14 22H19" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg>
      </button>
    </div>
    <div class="rtabs" class:sorting={!!dragging} role="tablist" aria-label={t('top.repos')} bind:this={strip}>
      {#each repo.tabs as root (root)}
        {@const on = root === repo.root}
        {@const sync = repo.syncOf(root)}
        <div class="rt" class:on role="presentation" animate:flip={{ duration: 150 }}>
          <button role="tab" aria-selected={on} title={root} onclick={() => repo.activate(root)} onpointerdown={(e) => startTabDrag(e, root)}>
            <span class="nm">{label(root)}</span>
            {#if sync.ahead || sync.behind}
              <span class="ct">
                {#if sync.behind}<span class="dn" title={t('top.toPull', { n: sync.behind })}><Icon name="down" size={11} />{sync.behind}</span>{/if}
                {#if sync.ahead}<span class="up" title={t('top.toPush', { n: sync.ahead })}><Icon name="up" size={11} />{sync.ahead}</span>{/if}
              </span>
            {/if}
          </button>
          <button class="x" aria-label={t('top.closeTab', { name: label(root) })} title={t('top.closeTab', { name: label(root) })} onclick={() => repo.closeTab(root)}><Icon name="x" size={12} /></button>
        </div>
      {/each}
      <button class="ib xs add" aria-haspopup="menu" aria-label={t('top.open')} title="{t('top.open')} (Ctrl+O)" onclick={openMenu}><Icon name="plus" size={14} /></button>
    </div>
    <div class="dragfill" data-tauri-drag-region></div>
    {#if win}
      <div class="caption" role="group" aria-label={t('top.window')}>
        <button aria-label={t('top.minimize')} title={t('top.minimize')} onclick={() => win?.minimize()}><svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5h10"/></svg></button>
        <button aria-label={maximized ? t('top.restore') : t('top.maximize')} title={maximized ? t('top.restore') : t('top.maximize')} onclick={() => win?.toggleMaximize()}>
          {#if maximized}<svg viewBox="0 0 10 10" aria-hidden="true"><path d="M2.5 2.5v-2h7v7h-2M.5 2.5h7v7h-7z"/></svg>{:else}<svg viewBox="0 0 10 10" aria-hidden="true"><path d="M.5.5h9v9h-9z"/></svg>{/if}
        </button>
        <button class="close" aria-label={t('top.close')} title={t('top.close')} onclick={() => win?.close()}><svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 0l10 10M10 0 0 10"/></svg></button>
      </div>
    {/if}
  </header>

  <div class="toolbar">
    {#if repo.status && b}
      <div class="repo-ctl">
        <button class="branchbtn" aria-haspopup="menu" title="{branchLabel} — {t('top.switchBranch')}" onclick={branchMenu}>
          <Icon name="branch" />
          {#if b.head}<MidName name={b.head} />{:else}<span class="det">{branchLabel}</span>{/if}
          <Icon name="chev" size={13} class="chev" />
        </button>
        <div class="sync" class:pulling={repo.syncing === 'pull'} role="group" aria-label={t('top.sync')}>
          <div class="cap" role="status" class:busy={!!repo.syncing} title={b.upstream ?? t('top.noUpstream')}>
            {#if repo.syncing}
              <span class="g work"><Spinner size={14} />{t('top.working', { op: repo.syncing === 'fetch' ? t('top.fetch') : repo.syncing === 'pull' ? t('top.pull') : t('top.push') })}</span>
            {:else if !b.upstream}
              <span class="no">{t('top.noUpstreamShort')}</span>
            {:else if b.ahead || b.behind}
              {#if b.behind}<span class="dn" title={t('top.toPull', { n: b.behind })}><Icon name="down" size={12} />{b.behind}</span>{/if}
              {#if b.ahead}<span class="up" title={t('top.toPush', { n: b.ahead })}><Icon name="up" size={12} />{b.ahead}</span>{/if}
            {:else}
              <span class="g ok"><Icon name="check" size={12} />{t('top.inSync')}</span>
            {/if}
          </div>
          <div class="grp acts">
            <button class="icon" class:run={repo.syncing === 'fetch'} disabled={repo.busy} aria-label={t('top.fetch')} title="{t('top.fetch')} (Ctrl+Shift+F)" onclick={() => repo.sync('fetch')}>{#if repo.syncing === 'fetch'}<Spinner />{:else}<Icon name="refresh" />{/if}</button>
            <button class:run={repo.syncing === 'pull'} class:go={b.behind > 0} class:dn={b.behind > 0} disabled={repo.busy || !b.upstream} title={b.upstream ? `${t('top.pull')} ${b.upstream} (Ctrl+Shift+L)` : t('top.noUpstream')} onclick={() => repo.sync('pull')}>{#if repo.syncing === 'pull'}<Spinner />{:else}<Icon name="pull" />{/if}<span class="lbl">{t('top.pull')}</span></button>
            <button class:run={repo.syncing === 'push'} class:go={b.ahead > 0 || !b.upstream} class:up={b.ahead > 0 || !b.upstream} disabled={repo.busy} title="{t('top.push')}{b.ahead ? ` ${b.ahead}` : ''} (Ctrl+Shift+P)" onclick={() => repo.sync('push')}>{#if repo.syncing === 'push'}<Spinner />{:else}<Icon name="push" />{/if}<span class="lbl">{t('top.push')}</span></button>
          </div>
          {#if b.head}
            <div class="grp prsplit" role="group" aria-label={t('host.menu')}>
              <button class="prmain" class:has={!!pr} title={pr ? t('host.pr', { number: pr.number, state: pr.draft ? 'DRAFT' : pr.state }) : t('host.create', { branch: b.head })} onclick={() => (pr ? openPr() : integrations.openLink('create_pr'))}>
                <Icon name="pr" />
                {#if pr}<i class="prdot {pr.state.toLowerCase()}"></i><span class="lbl">#{pr.number}</span>{:else}<span class="lbl">{t('host.createShort')}</span>{/if}
              </button>
              {#if pulls.available}
                <button class="icon prlist" class:on={layout.prs} aria-pressed={layout.prs} aria-label={t('pr.title')} title="{t('pr.title')} (Ctrl+4)" onclick={() => showPulls(settings.open || !layout.prs)}>
                  <Icon name="inbox" />{#if pulls.waiting}<span class="cnt acc">{pulls.waiting}</span>{/if}
                </button>
              {/if}
              <button class="icon prmenu" aria-haspopup="menu" aria-label={t('host.menu')} title={t('host.menu')} onclick={hostMenu}><Icon name="chev" size={13} /></button>
            </div>
          {/if}
        </div>
      </div>
    {/if}
    <div class="sp"></div>
    <button class="cmdk" title="{t('top.palette')} (Ctrl+K)" onclick={onpalette}><Icon name="search" size={14} /><span>{t('top.palette')}</span><kbd>Ctrl K</kbd></button>
    {#if repo.status}
      <div class="tb-right">
        <div class="grp" role="group" aria-label={t('top.history')}>
          <button class="icon" disabled={repo.busy || !repo.undoState.undo} aria-label={t('top.undo')} title={repo.undoState.undo ? `${t('top.undo')}: ${repo.undoState.undo} (z)` : t('top.nothingToUndo')} onclick={() => repo.undo()}><Icon name="undo" /></button>
          <button class="icon" disabled={repo.busy || !repo.undoState.redo} aria-label={t('top.redo')} title={repo.undoState.redo ? `${t('top.redo')}: ${repo.undoState.redo} (Shift+Z)` : t('top.nothingToRedo')} onclick={() => repo.redo()}><Icon name="redo" /></button>
          <button class="icon" class:on={repo.timeOpen} aria-haspopup="dialog" aria-expanded={repo.timeOpen} aria-label="Time machine" title="Time machine: reflog and restore points (Ctrl+3)" onclick={() => (repo.timeOpen = !repo.timeOpen)}><Icon name="reflog" /></button>
        </div>
        <button class="ib" class:on={workspace.editing} aria-pressed={workspace.editing} disabled={layout.narrow || settings.open} aria-label={workspace.editing ? t('top.layoutDone') : t('top.layout')} title={workspace.editing ? t('top.layoutDone') : t('top.layout')} onclick={() => (workspace.editing ? workspace.done() : workspace.begin())}><Icon name="panels" /></button>
      </div>
      <button class="ib tb-more" aria-haspopup="menu" aria-label={t('top.more')} title={t('top.more')} onclick={moreMenu}><Icon name="more" /></button>
    {:else}
      <button class="btn" onclick={() => repo.pickAndOpen()}><Icon name="folderOpen" />{t('top.open')}</button>
    {/if}
    <button class="ib gear" class:on={settings.open} aria-pressed={settings.open} aria-label={t('top.settingsItem')} title={t('top.settings')} onclick={() => (settings.open = !settings.open)}><Icon name="gear" /></button>
  </div>
</div>

<style>
  .top { display: flex; flex-direction: column; min-width: 0; }
  /* Row 1: brand and repository tabs (tabs attach to the toolbar below like browser tabs). */
  .titlebar { display: flex; align-items: flex-end; gap: 10px; height: 38px; padding: 0 0 0 14px; background: var(--bg); min-width: 0; }
  .brand { display: flex; align-items: center; gap: 8px; align-self: center; flex: none; padding-right: 6px; font: 700 15px var(--display); letter-spacing: -.01em; }
  .brand svg { width: 20px; height: 20px; }
  .brandbtn { display: grid; place-items: center; width: 30px; height: 30px; padding: 0; border-radius: 8px; color: inherit; }
  .brandbtn:hover { background: var(--hover); }
  .rtabs { position: relative; display: flex; align-items: flex-end; gap: 2px; height: 100%; min-width: 0; overflow: hidden; padding: 0 1px; /* room for the active tab's 1px outline, which overflow would otherwise clip */ }
  .rt { display: flex; align-items: center; width: 190px; min-width: 70px; flex: 0 1 auto; height: 31px; border-radius: 8px 8px 0 0; color: var(--faint); }
  .rt:hover { color: var(--dim); background: var(--hover); }
  .rt.on { background: var(--bg2); color: var(--ink); box-shadow: 0 0 0 1px var(--line); clip-path: inset(-1px -1px 0 -1px); }
  .rt > button[role=tab] { flex: 1; min-width: 0; display: flex; align-items: center; gap: 8px; height: 100%; padding: 0 4px 0 12px; font-weight: 500; }
  .sorting, .sorting button { cursor: grabbing; }
  .nm { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ct { display: flex; gap: 6px; flex: none; margin-left: auto; font: 600 11px var(--mono); }
  .ct span { display: flex; align-items: center; gap: 1px; }
  .ct .up { color: var(--amber); } .ct .dn { color: var(--cyan); }
  .x { width: 20px; height: 20px; padding: 0; margin-right: 6px; border-radius: 4px; display: grid; place-items: center; color: var(--faint); opacity: 0; flex: none; }
  .rt:hover .x, .rt.on .x, .x:focus-visible { opacity: 1; }
  .x:hover { background: var(--hover); color: var(--ink); }
  .dragfill { flex: 1; align-self: stretch; min-width: 24px; }
  .caption { display: flex; align-self: stretch; flex: none; }
  .caption button { width: 46px; display: grid; place-items: center; color: var(--dim); border-radius: 0; }
  .caption button:hover { background: var(--hover); color: var(--ink); }
  .caption .close:hover { background: #c42b1c; color: #fff; }
  .caption svg { width: 10px; height: 10px; fill: none; stroke: currentColor; stroke-width: 1; }
  .add { align-self: flex-end; margin: 0 0 4px 2px; }

  /* Row 2: branch + sync (one unit: "this branch, move it"), views, search, secondary actions. */
  .toolbar { display: flex; align-items: center; gap: 8px; height: 48px; padding: 0 10px 0 14px; background: var(--bg2); border-block: 1px solid var(--line); min-width: 0; }
  .sp { flex: 1; }
  .repo-ctl { display: flex; align-items: center; gap: 6px; min-width: 0; flex: 0 1 auto; }
  .branchbtn { display: flex; align-items: center; gap: 8px; height: 30px; padding: 0 8px 0 9px; border-radius: 8px; border: 1px solid var(--line2); background: var(--panel); min-width: 150px; max-width: 520px; flex: 0 1 auto; font: 500 12px var(--mono); }
  .branchbtn:hover { border-color: var(--line3); background: var(--panel2); }
  .branchbtn > :global(.ic:first-child) { color: var(--amber); }
  .branchbtn :global(.chev) { color: var(--faint); margin-left: auto; }
  .det { color: var(--amber); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  /* Sync: a status capsule (what's the state) beside plain actions (what can I do). Amber = to push, cyan = to pull. */
  .sync { display: flex; align-items: center; gap: 8px; flex: none; --op: var(--amber); }
  .sync.pulling { --op: var(--cyan); }
  .cap { display: flex; align-items: center; gap: 10px; height: 30px; padding: 0 12px; border-radius: 15px; background: var(--panel2); font: 600 12px var(--mono); white-space: nowrap; }
  .cap span { display: flex; align-items: center; gap: 3px; }
  .cap .up { color: var(--amber); } .cap .dn { color: var(--cyan); }
  .cap .g, .cap .no { font-family: var(--ui); font-weight: 500; gap: 5px; }
  .cap .ok { color: var(--green); } .cap .no { color: var(--red); } .cap .work { color: var(--op); }
  .acts > button.go { color: var(--ink); font-weight: 650; background: var(--hover); }
  .acts > button.go.up :global(.ic) { color: var(--amber); }
  .acts > button.go.dn :global(.ic) { color: var(--cyan); }
  /* The running action stays lit while the rest of the toolbar is disabled. */
  .acts > button.run[disabled] { opacity: 1; color: var(--op); background: color-mix(in srgb, var(--op) 10%, transparent); }
  .cmdk { display: flex; align-items: center; gap: 9px; flex: 0 1 280px; min-width: 170px; height: 30px; padding: 0 6px 0 10px; border-radius: 8px; border: 1px solid var(--line2); background: var(--bg); color: var(--faint); }
  .cmdk:hover { border-color: var(--line3); color: var(--dim); }
  .cmdk span { flex: 1; text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tb-right { display: flex; align-items: center; gap: 4px; flex: none; }
  .prmain { display: flex; align-items: center; gap: 6px; }
  .prdot { width: 7px; height: 7px; border-radius: 50%; flex: none; background: var(--faint); }
  .prdot.open { background: var(--green); } .prdot.merged { background: var(--violet); } .prdot.closed { background: var(--red); }
  .prsplit > .prlist { padding: 0 8px; }
  .prsplit > .prlist.on { color: var(--amber); background: var(--amber-soft); }
  .prmenu { padding: 0 4px; }
  .tb-more { display: none; }

  /* Width steps: what gives way first. Push and the branch name are the last to shrink. */
  @container app (max-width: 1280px) {
    .cmdk { flex: none; min-width: 0; }
    .cmdk span { display: none; }
      }
  @container app (max-width: 1000px) {
    .sync .acts > button:not(.go) .lbl { display: none; }
    .sync .acts > button:not(.go) { padding: 0 8px; }
    .prmain .lbl { display: none; }
    .cap .g { font-size: 0; gap: 0; } .cap .g :global(.ic) { font-size: 12px; }
    .branchbtn :global(.d) { display: none; }
    .tb-right { display: none; }
    .tb-more { display: inline-grid; }
  }
  @container app (max-width: 820px) {
      }
</style>
