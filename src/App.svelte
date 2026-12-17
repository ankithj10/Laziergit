<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { brand } from './lib/brand';
  import { t } from './lib/i18n';
  import { integrations } from './lib/stores/integrations.svelte';
  import CommandDialog from './lib/ui/CommandDialog.svelte';
  import { historyCache } from './lib/stores/historyCache';
  import { commitCache } from './lib/stores/commitCache';
  import { AutoFetcher, FETCH_TICK_MS } from './lib/stores/autoFetch';
  import { PrWatch } from './lib/stores/prWatch';
  import { ipc } from './lib/ipc';
  import { contextOf, dispatchKey, keymap, registerAction, trackFocus } from './lib/keymap/actions.svelte';
  import { focusList, leaveFilter, navigate, trackNavigation } from './lib/keymap/navigate';
  import { settings } from './lib/settings/settings.svelte';
  import { auth } from './lib/stores/auth.svelte';
  import { confirmDialog } from './lib/stores/confirm.svelte';
  import { repo } from './lib/stores/repo.svelte';
  import { shell } from './lib/stores/shell.svelte';
  import { update } from './lib/stores/update.svelte';
  import Changes from './views/Changes.svelte';
  import PullRequests from './views/PullRequests.svelte';
  import { pulls } from './lib/stores/pulls.svelte';
  import AuthPrompt from './lib/ui/AuthPrompt.svelte';
  import Confirm from './lib/ui/Confirm.svelte';
  import EnvironmentDialog from './lib/ui/EnvironmentDialog.svelte';
  import { environments } from './lib/stores/environments.svelte';
  import History from './views/History.svelte';
  import TimeMachine from './lib/ui/TimeMachine.svelte';
  import CompareBar from './lib/ui/CompareBar.svelte';
  import Compare from './views/Compare.svelte';
  import Settings from './views/Settings.svelte';
  import CommandLog from './lib/ui/CommandLog.svelte';
  import Palette from './lib/ui/Palette.svelte';
  import NewBranch from './lib/ui/NewBranch.svelte';
  import NewTag from './lib/ui/NewTag.svelte';
  import NewRemote from './lib/ui/NewRemote.svelte';
  import NewStash from './lib/ui/NewStash.svelte';
  import BranchCleanup from './lib/ui/BranchCleanup.svelte';
  import MenuHost from './lib/ui/MenuHost.svelte';
  import Sidebar from './lib/ui/Sidebar.svelte';
  import { layout } from './lib/stores/layout.svelte';
  import { pane } from './lib/stores/pane.svelte';
  import { workspace } from './lib/stores/workspace.svelte';
  import WorkspaceCanvas from './lib/ui/WorkspaceCanvas.svelte';
  import { menu } from './lib/stores/menu.svelte';
  import StatusBar from './lib/ui/StatusBar.svelte';
  import TopBar from './lib/ui/TopBar.svelte';
  import Welcome from './views/Welcome.svelte';

  let paletteOpen = $state(false);
  let canvasRef = $state<{ start: () => void }>();
  /** Concept A workspace: files, branches, commits and diff on screen together (Changes and History share one grid). */
  const wsOn = $derived(!!repo.status && !settings.open && !layout.prs);
  /** Which panel owns the diff column: the working-tree file or the selected commit. */
  const diffPane = $derived(pane.active);
  function trackPane(e: Event) {
    const el = e.target as HTMLElement | null;
    if (el?.closest?.('.files')) pane.claim('files');
    else if (el?.closest?.('.list-col')) pane.claim('commits');
  }
  // Follow the working tree: a clean tree shows the commit, new changes or conflicts show the files.
  $effect(() => {
    const st = repo.status;
    if (!st) return;
    const root = repo.root;
    const dirty = st.entries.length > 0;
    const conflicts = st.entries.filter((e) => e.staged === 'conflicted').length;
    untrack(() => pane.sync(root, dirty, conflicts));
  });
  // Picking a branch's history in the sidebar is a request to look at commits.
  let shownHistoryBranch = repo.historyBranch;
  $effect(() => {
    const b = repo.historyBranch;
    untrack(() => {
      if (b !== shownHistoryBranch) pane.claim('commits');
      shownHistoryBranch = b;
    });
  });
  /** Something renders in the banner row above the panels. */
  const hasBanner = $derived(!!repo.compare || (!!pulls.returnTo && pulls.returnTo.root === repo.root) || (integrations.commands.has_repo_file && !integrations.commands.repo_trusted) || !!repo.status?.operation);
  const hasConflicts = $derived((repo.status?.entries ?? []).some((e) => e.staged === 'conflicted'));

  // A folder that is not a repository: offer `git init` instead of a bare error.
  $effect(() => {
    const path = repo.notARepo;
    if (!path) return;
    repo.notARepo = null;
    repo.error = null;
    void confirmDialog
      .ask('Not a git repository', `${path}

Initialize a new repository in this folder?`, { confirmLabel: 'Initialize' })
      .then((ok) => {
        if (ok) void repo.init(path);
      });
  });

  // Integrations follow the open repository: custom commands on open, commands again after
  // history changes (a pull can bring a new commands file), pull request status per branch when enabled.
  $effect(() => {
    void repo.root;
    void repo.historyRev;
    void integrations.refreshCommands();
  });
  $effect(() => {
    void repo.root;
    void repo.status?.branch.head;
    void settings.data.showPrState;
    void integrations.refreshPr();
  });
  // The pull request list depends on the setting, the repository's remotes and an installed CLI.
  $effect(() => {
    void repo.root;
    void repo.remotes;
    void settings.data.showPrState;
    untrack(() => void pulls.detect());
  });
  // The pull request badge: check review requests in the background, when turned on.
  const prWatch = new PrWatch((roots) => pulls.watch(roots));
  const prWatchOn = $derived(!import.meta.env.DEV && settings.data.showPrState && settings.data.prAutoRefresh); // TEMP: DEV lists samples
  $effect(() => {
    if (!prWatchOn) return;
    const run = (returned: boolean) => {
      if (document.visibilityState === 'visible') prWatch.tick([...repo.tabs], returned);
    };
    const onFocus = () => run(true);
    const timer = setInterval(() => run(false), FETCH_TICK_MS);
    window.addEventListener('focus', onFocus);
    return () => {
      clearInterval(timer);
      window.removeEventListener('focus', onFocus);
    };
  });
  // Resolve hosting links ahead of time so the hosting dropdown opens without waiting on git.
  $effect(() => {
    void repo.root;
    void repo.status?.branch.head;
    void repo.status?.branch.upstream;
    void repo.remotes;
    void integrations.loadHosting();
  });
  // Auto-fetch: the open tab once per interval while the window is visible, and the other tabs less often if enabled.
  // A newly opened repository is fetched on the first tick after it appears.
  const fetcher = new AutoFetcher(
    (root) => repo.canAutoFetch(root),
    (root, active) => (active ? repo.autoFetch() : repo.fetchInBackground(root)),
  );
  // The inputs go through $derived so the timer restarts only when their values change.
  const fetchOn = $derived(settings.data.autoFetch);
  const fetchEvery = $derived(settings.data.autoFetchInterval);
  const fetchAll = $derived(settings.data.autoFetchAllTabs);
  $effect(() => {
    if (!fetchOn) return;
    const every = fetchEvery;
    const all = fetchAll;
    const timer = setInterval(() => {
      if (document.visibilityState === 'visible') fetcher.tick(repo.tabs, repo.root, every, all);
    }, FETCH_TICK_MS);
    return () => clearInterval(timer);
  });
  // The command log is fetched only while its panel is visible; catch up when it appears.
  $effect(() => {
    repo.logWanted = settings.data.showCommandLog || shell.open;
    if (repo.logWanted) void repo.refreshLog();
  });
  // Layered config files: re-read when a repository opens and whenever the window regains focus (hot reload).
  async function loadLayers() {
    try {
      settings.setLayers(await ipc.configLayers(repo.root));
    } catch {
      /* no config directory: stored settings only */
    }
  }
  $effect(() => {
    void repo.root;
    void loadLayers();
  });
  // Global custom commands show up in the palette; ones that need a selection live in their view's menu.
  $effect(() => {
    const offs = integrations.globals().map(({ cmd, source }) =>
      registerAction({ id: `custom.${source}.${cmd.id}`, title: `Custom: ${cmd.title}`, keys: [], enabled: () => !!repo.root, run: () => integrations.start(cmd, source) }),
    );
    return () => offs.forEach((o) => o());
  });

  // One palette entry per saved environment; re-registered whenever the list changes.
  $effect(() => {
    const offs = environments.list.map((e) =>
      registerAction({ id: `env.open.${e.id}`, title: t('env.open', { name: e.name }), keys: [], run: () => { void repo.openAll(e.repos); } }),
    );
    return () => offs.forEach((o) => o());
  });

  function cycleTab(step: number) {
    const i = repo.tabs.indexOf(repo.root ?? '');
    const n = repo.tabs.length;
    if (i >= 0 && n > 1) void repo.activate(repo.tabs[(i + step + n) % n]);
  }

  onMount(() => {
    document.title = brand.windowTitle;
    const offs = [
      registerAction({ id: 'palette.open', title: 'Open command palette', keys: ['ctrl+k', '?'], run: () => { paletteOpen = true; } }),
      registerAction({ id: 'settings.open', title: 'Open settings', keys: ['ctrl+,'], run: () => { settings.open = !settings.open; } }),
      registerAction({ id: 'update.check', title: t('update.action'), keys: [], run: () => { if (settings.open) document.getElementById('s-updates')?.scrollIntoView({ block: 'start' }); else { update.reveal = true; settings.open = true; } void update.check(); } }),
      registerAction({ id: 'repo.open', title: 'Open repository…', keys: ['ctrl+o'], run: () => repo.pickAndOpen() }),
      registerAction({ id: 'env.new', title: t('env.new'), keys: [], run: () => environments.startNew() }),
      registerAction({ id: 'env.saveTabs', title: t('env.saveTabs'), keys: [], enabled: () => repo.tabs.length > 0, run: () => environments.startNew(repo.tabs) }),
      registerAction({ id: 'tab.close', title: 'Close repository tab', keys: ['ctrl+w'], enabled: () => !!repo.root, run: () => { if (repo.root) void repo.closeTab(repo.root); } }),
      registerAction({ id: 'tab.next', title: 'Next repository tab', keys: ['ctrl+tab'], enabled: () => repo.tabs.length > 1, run: () => cycleTab(1) }),
      registerAction({ id: 'tab.prev', title: 'Previous repository tab', keys: ['ctrl+shift+tab'], enabled: () => repo.tabs.length > 1, run: () => cycleTab(-1) }),
      registerAction({ id: 'repo.refresh', title: 'Refresh', keys: ['ctrl+r', 'R'], enabled: () => !!repo.root, run: () => repo.refresh() }),
      registerAction({ id: 'layout.customize', title: 'Customize workspace layout (move and resize panels)', keys: [], enabled: () => wsOn && !layout.narrow, run: () => canvasRef?.start() }),
      registerAction({ id: 'layout.reset', title: 'Reset workspace layout', keys: [], enabled: () => workspace.custom, run: () => workspace.reset() }),
      registerAction({ id: 'side.toggle', title: 'Show or hide the branches drawer (narrow windows)', keys: ['ctrl+b'], enabled: () => layout.narrow && wsOn, run: () => layout.toggleSide() }),
      registerAction({ id: 'log.toggle', title: 'Toggle command log', keys: ['ctrl+j', '@'], run: () => settings.update({ showCommandLog: !settings.data.showCommandLog }) }),
      registerAction({ id: 'shell.toggle', title: 'Show or hide the command prompt', keys: ['ctrl+`'], enabled: () => !!repo.root, run: () => shell.toggle() }),
      registerAction({ id: 'focus.files', title: 'Focus the changed files', keys: ['2'], enabled: () => !!repo.root && !settings.open, run: async () => { layout.prs = false; await tick(); focusList('files'); } }),
      registerAction({ id: 'focus.branches', title: 'Focus the branch list', keys: ['3'], enabled: () => !!repo.root && !settings.open, run: async () => { layout.prs = false; await tick(); focusList('branches'); } }),
      registerAction({ id: 'focus.commits', title: 'Focus the commit list', keys: ['4'], enabled: () => !!repo.root && !settings.open, run: async () => { layout.prs = false; await tick(); focusList('commits'); } }),
      registerAction({
        id: 'filter.focus',
        title: 'Filter the current list',
        keys: ['/'],
        enabled: () => !!repo.root && !settings.open,
        run: () => {
          // The current view's own filter first, then the sidebar's.
          const el = document.querySelector<HTMLInputElement>('.stage [data-filter]') ?? document.querySelector<HTMLInputElement>('[data-filter]');
          el?.focus();
          el?.select();
        },
      }),
      registerAction({
        id: 'worktree.nuke',
        title: 'Nuke working tree (reset to HEAD, remove untracked)',
        keys: [],
        danger: true,
        enabled: () => !!repo.status?.entries.length && !repo.status.operation,
        run: async () => {
          const entries = repo.status?.entries ?? [];
          const untracked = entries.filter((e) => e.unstaged === 'untracked').length;
          const tracked = entries.length - untracked;
          const ok = await confirmDialog.ask(
            t('cf.nuke.title'),
            t('cf.nuke.body', {
              tracked: t(tracked === 1 ? 'cf.changedFiles.one' : 'cf.changedFiles.many', { n: tracked }),
              untracked: t(untracked === 1 ? 'cf.untrackedFiles.one' : 'cf.untrackedFiles.many', { n: untracked }),
            }),
            { confirmLabel: t('cf.nuke'), danger: true },
          );
          if (ok) await repo.nukeWorkingTree();
        },
      }),
      registerAction({ id: 'stash.push', title: 'Stash all changes (incl. untracked)', keys: [], enabled: () => !!repo.status?.entries.length, run: () => repo.stashPush('') }),
      registerAction({ id: 'stash.pop', title: 'Pop latest stash', keys: [], enabled: () => repo.stashes.length > 0, run: () => repo.stashAction(0, 'pop') }),
      registerAction({ id: 'rebase.continue', title: 'Continue rebase / cherry-pick / revert', keys: [], enabled: () => ['rebasing', 'cherry-picking', 'reverting'].includes(repo.status?.operation ?? ''), run: () => repo.rebaseAction('continue') }),
      registerAction({ id: 'rebase.skip', title: 'Skip commit (rebase)', keys: [], enabled: () => ['rebasing', 'cherry-picking', 'reverting'].includes(repo.status?.operation ?? ''), run: () => repo.rebaseAction('skip') }),
      registerAction({ id: 'rebase.abort', title: 'Abort rebase / cherry-pick / revert', keys: [], enabled: () => ['rebasing', 'cherry-picking', 'reverting'].includes(repo.status?.operation ?? ''), run: () => repo.rebaseAction('abort') }),
      registerAction({ id: 'merge.abort', title: 'Abort merge', keys: [], enabled: () => repo.status?.operation === 'merging', run: () => repo.abortMerge() }),
      registerAction({
        id: 'reset.hard',
        title: 'Hard reset to upstream',
        keys: [],
        danger: true,
        enabled: () => !!repo.status?.branch.upstream,
        run: async () => {
          const up = repo.status?.branch.upstream;
          if (!up) return;
          const ok = await confirmDialog.ask(t('cf.hardReset.title'), t('cf.hardReset.body', { up }), { confirmLabel: t('cf.reset'), danger: true });
          if (ok) await repo.reset(up, 'hard');
        },
      }),
      ...(['good', 'bad', 'skip'] as const).map((v) =>
        registerAction({ id: `bisect.${v}`, title: `Bisect: mark current commit ${v}`, keys: [], enabled: () => repo.status?.operation === 'bisecting' && !repo.bisect?.culprit, run: async () => { await repo.bisectMark(v); } }),
      ),
      registerAction({ id: 'bisect.reset', title: 'Bisect: stop and return to the branch', keys: [], enabled: () => repo.status?.operation === 'bisecting', run: async () => { await repo.bisectReset(); } }),
      registerAction({ id: 'prs.open', title: t('pr.open'), keys: ['ctrl+4'], enabled: () => pulls.available, run: () => { const show = settings.open || !layout.prs; settings.open = false; layout.prs = show; } }),
      registerAction({ id: 'host.createPr', title: 'Open a pull request for the current branch', keys: [], enabled: () => !!repo.status?.branch.head, run: () => integrations.openLink('create_pr') }),
      registerAction({ id: 'host.prs', title: 'Open pull requests on the host', keys: [], enabled: () => !!repo.root, run: () => integrations.openLink('prs') }),
      registerAction({ id: 'host.repo', title: 'Open repository on the host', keys: [], enabled: () => !!repo.root, run: () => integrations.openLink('repo') }),
      registerAction({ id: 'host.copyPr', title: 'Copy pull request link', keys: [], enabled: () => !!repo.status?.branch.head, run: () => integrations.copyPrLink() }),
      registerAction({
        id: 'compare.start',
        title: 'Compare two refs',
        keys: [],
        enabled: () => !!repo.root,
        run: () => {
          const head = repo.status?.branch.head ?? 'HEAD';
          const other = repo.branches.find((b) => !b.remote && b.name !== head)?.name ?? 'HEAD';
          repo.startCompare(other, head);
        },
      }),
      registerAction({ id: 'compare.exit', title: 'Exit compare', keys: [], enabled: () => !!repo.compare, run: () => repo.endCompare() }),
      registerAction({ id: 'view.reflog', title: 'Time machine: show reflog and restore points', keys: ['ctrl+3'], enabled: () => !!repo.root, run: () => { settings.open = false; repo.timeOpen = !repo.timeOpen; } }),
      registerAction({ id: 'undo', title: 'Undo last action', keys: ['z'], enabled: () => !!repo.undoState.undo, run: () => repo.undo() }),
      registerAction({ id: 'redo', title: 'Redo', keys: ['Z'], enabled: () => !!repo.undoState.redo, run: () => repo.redo() }),
      registerAction({ id: 'op.cancel', title: 'Cancel running fetch/pull/push', keys: ['ctrl+.'], enabled: () => !!repo.syncing, run: () => repo.cancelSync() }),
      registerAction({ id: 'fetch.auto', title: 'Toggle background fetch', keys: [], enabled: () => !settings.locked('autoFetch'), run: () => { const on = !settings.data.autoFetch; settings.update({ autoFetch: on }); repo.notify(on ? 'Background fetch on' : 'Background fetch off'); } }),
      registerAction({ id: 'branch.previous', title: 'Switch to the previous branch', keys: [], enabled: () => !!repo.root, run: () => repo.checkoutPrevious() }),
      registerAction({ id: 'branch.cleanup', title: t('clean.action'), keys: [], enabled: () => !!repo.root, run: () => { layout.dialog = 'cleanup'; } }),
      registerAction({ id: 'remote.fetch', title: 'Fetch all remotes', keys: ['ctrl+shift+f'], enabled: () => !!repo.root, run: () => repo.sync('fetch') }),
      registerAction({ id: 'remote.pull', title: 'Pull', keys: ['ctrl+shift+l', 'p'], enabled: () => !!repo.status?.branch.upstream, run: () => repo.sync('pull') }),
      registerAction({ id: 'remote.push', title: 'Push', keys: ['ctrl+shift+p', 'P'], enabled: () => !!repo.root, run: () => repo.sync('push') }),
      registerAction({
        id: 'remote.forcePush',
        title: 'Force push (with lease)',
        keys: [],
        danger: true,
        enabled: () => !!repo.root,
        run: async () => {
          const ok = await confirmDialog.ask(
            t('cf.forcePush.title'),
            t('cf.forcePush.body', { upstream: repo.status?.branch.upstream ?? t('cf.forcePush.upstream') }),
            { confirmLabel: t('cf.forcePush'), danger: true },
          );
          if (ok) await repo.sync('push', true);
        },
      }),
    ];
    const unlisteners: (() => void)[] = [];
    // Hidden window: pause CSS animations and defer watcher refreshes; catch up when it is shown again.
    const onVisibility = () => {
      const hidden = document.visibilityState === 'hidden';
      document.documentElement.toggleAttribute('data-idle', hidden);
      // Rows of the tabs in the background are rebuilt from their first page when needed; the active tab keeps its own.
      if (hidden) {
        historyCache.trim(repo.root);
        commitCache.clear();
      }
      void ipc.setLowMemory(hidden).catch(() => {});
      if (!hidden) void repo.drainPending();
    };
    document.addEventListener('visibilitychange', onVisibility);
    unlisteners.push(() => document.removeEventListener('visibilitychange', onVisibility));
    onVisibility();
    const track =(p: Promise<() => void>) => void p.then((u) => unlisteners.push(u));
    track(ipc.onRepoChanged((e) => {
      if (e.root === repo.root) void repo.refreshFor(e.scopes);
      else if (!e.scopes.length || e.scopes.includes('refs') || e.scopes.includes('stash')) {
        repo.markOutdated(e.root);
        void repo.refreshCounts(e.root);
      }
    }));
    track(ipc.onProgress((e) => {
      repo.setProgress(e.root, e.line);
    }));
    track(ipc.onAuthPrompt((p) => auth.push(p)));

    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      const typing = t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement;
      if (typing && leaveFilter(e)) return;
      // Plain-letter shortcuts must not fire while typing; ctrl combos always do.
      if (typing && !(e.ctrlKey || e.metaKey)) return;
      if (paletteOpen || layout.dialog || menu.current || confirmDialog.current || environments.editing || auth.current || keymap.capturing) return;
      if (!dispatchKey(e, contextOf(e.target))) navigate(e);
    };
    // Suppress the native browser context menu app-wide. Custom menus handle their own
    // targets; text fields keep the native menu for cut/copy/paste.
    const onContextMenu = (e: MouseEvent) => {
      const t = e.target as HTMLElement | null;
      if (t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement || t?.isContentEditable) return;
      e.preventDefault();
    };
    window.addEventListener('contextmenu', onContextMenu);
    window.addEventListener('keydown', onKey);
    window.addEventListener('focus', loadLayers);
    const untrack = trackFocus();
    const untrackNavigation = trackNavigation();
    return () => {
      untrack();
      untrackNavigation();
      window.removeEventListener('contextmenu', onContextMenu);
      window.removeEventListener('focus', loadLayers);
      window.removeEventListener('keydown', onKey);
      offs.forEach((o) => o());
      unlisteners.forEach((u) => u());
    };
  });
</script>

<div class="shell">
  <TopBar onpalette={() => (paletteOpen = true)} />
  <div class="main" class:drawer={layout.drawer} class:ws={wsOn} class:custom={wsOn} class:nobanner={!hasBanner} class:cmp={wsOn && !!repo.compare} class:pane-files={diffPane === 'files'} class:pane-commits={diffPane === 'commits'} onclickcapture={trackPane} onfocusin={trackPane} style={workspace.cssVars}>
    <Sidebar />
    <!-- Narrow windows: the side panel is a drawer; clicking the work area closes it. -->
    <div class="scrim" role="presentation" onclick={() => (layout.drawer = false)}></div>
    <section class="stage">
      {#if settings.open}
        <Settings />
      {:else}
      <div class="banners">
      {#if repo.compare && wsOn}<CompareBar />{/if}
      {#if pulls.returnTo && pulls.returnTo.root === repo.root}
        <div class="banner" role="status">
          <span>{t('pr.banner', { number: pulls.returnTo.number, branch: pulls.returnTo.from })}</span>
          <button disabled={pulls.busy || repo.busy} onclick={() => pulls.goBack()}>{t('pr.goBack')}</button>
          <button onclick={() => pulls.dismissReturn()}>{t('pr.dismiss')}</button>
        </div>
      {/if}
      {#if integrations.commands.has_repo_file && !integrations.commands.repo_trusted}
        <div class="banner" role="status">
          <span>{t('cmd.untrusted')}</span>
          <button onclick={() => integrations.review()}>{t('cmd.review')}</button>
        </div>
      {/if}
      {#if repo.status?.operation === 'merging'}
        <div class="banner" role="status">
          <span>Merge in progress: resolve conflicts, stage the files and commit, or abort.</span>
          <button onclick={() => repo.abortMerge()}>Abort merge</button>
        </div>
      {:else if repo.status?.operation === 'rebasing' || repo.status?.operation === 'cherry-picking' || repo.status?.operation === 'reverting'}
        <div class="banner" role="status">
          <span>
            {repo.status.operation === 'rebasing' ? 'Rebase' : repo.status.operation === 'cherry-picking' ? 'Cherry-pick' : 'Revert'} in progress{repo.status.step ? ` (${repo.status.step})` : ''}:
            {hasConflicts ? 'resolve the conflicts and stage the files, then continue.' : 'no conflicts left, continue.'}
          </span>
          <button disabled={hasConflicts || repo.busy} onclick={() => repo.rebaseAction('continue')}>Continue</button>
          <button disabled={repo.busy} onclick={() => repo.rebaseAction('skip')} title="Leave out the commit being applied">Skip</button>
          <button disabled={repo.busy} onclick={() => repo.rebaseAction('abort')}>Abort</button>
        </div>
      {:else if repo.status?.operation === 'bisecting'}
        <div class="banner" role="status">
          {#if repo.bisect?.culprit}
            <span>First bad commit: <b class="mono">{repo.bisect.culprit.oid.slice(0, 7)}</b> {repo.bisect.culprit.subject}</span>
          {:else}
            <span>
              Bisecting{repo.bisect?.steps != null ? `: about ${repo.bisect.steps} ${repo.bisect.steps === 1 ? 'step' : 'steps'} left` : ''}.
              {#if repo.bisect?.current}Test <b class="mono">{repo.bisect.current.slice(0, 7)}</b> {repo.bisect.current_subject ?? ''}, then mark it.{:else}Mark a good and a bad commit to begin.{/if}
            </span>
            <button disabled={repo.busy} onclick={() => repo.bisectMark('good')}>Good</button>
            <button disabled={repo.busy} onclick={() => repo.bisectMark('bad')}>Bad</button>
            <button disabled={repo.busy} title="Cannot be tested (does not build, say)" onclick={() => repo.bisectMark('skip')}>Skip</button>
          {/if}
          <button disabled={repo.busy} onclick={() => repo.bisectReset()}>{repo.bisect?.culprit ? 'Finish' : 'Stop'}</button>
        </div>
      {:else if repo.status?.operation}
        <div class="banner" role="status"><span>A {repo.status.operation} operation is in progress (finish it with git).</span></div>
      {/if}
      </div>
      {#if layout.prs && repo.status}
        <PullRequests />
      {:else if wsOn}
        <WorkspaceCanvas bind:this={canvasRef} />
        <Changes />
        <History />
        {#if repo.compare}<Compare />{/if}
      {:else if repo.status}
        <Changes />
      {:else}
        <Welcome />
      {/if}
      {/if}
    </section>
  </div>
  {#if settings.data.showCommandLog || shell.open}<CommandLog />{/if}
  <StatusBar />
</div>

<MenuHost />
<Confirm />
<AuthPrompt />
<CommandDialog />
<EnvironmentDialog />
{#if repo.timeOpen && repo.status}<TimeMachine />{/if}
{#if paletteOpen}<Palette onclose={() => (paletteOpen = false)} />{/if}
{#if layout.dialog}
  {@const Popup = { branch: NewBranch, tag: NewTag, remote: NewRemote, stash: NewStash, cleanup: BranchCleanup }[layout.dialog]}
  <Popup onclose={() => (layout.dialog = null)} />
{/if}
{#if repo.toast}<div class="toast" role="status">{repo.toast}</div>{/if}

<style>
  .shell { height: 100%; display: grid; grid-template-columns: minmax(0, 1fr); grid-template-rows: auto minmax(0, 1fr) auto 28px; container: app / inline-size; }
  /* Rows are explicit: the command log renders nothing when hidden, and auto-placement would otherwise
     slide the status bar up into its row. */
  .shell > :global(.top) { grid-row: 1; }
  .shell > .main { grid-row: 2; }
  .shell > :global(.log) { grid-row: 3; }
  .shell > :global(.status) { grid-row: 4; }
  .main { position: relative; display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; padding: 10px 14px; min-height: 0; background: var(--bg); }
  .scrim { display: none; }
  /* The branches panel belongs to the workspace: no repository (Welcome) or Settings means no panel. It stays mounted so its filter and folds survive. */
  .main:not(.ws) > :global(.side) { display: none; }
  .stage { display: flex; flex-direction: column; gap: 10px; min-width: 0; min-height: 0; }
  .stage > :global(.changes), .stage > :global(.history), .stage > :global(.hwrap) { gap: 10px; }
  /* Narrow windows: the side panel leaves the grid and slides over the work area (Ctrl+B). */
  @container app (max-width: 1000px) {
    .main { grid-template-columns: minmax(0, 1fr); grid-template-rows: minmax(0, 1fr); }
    .main > .stage { grid-column: 1; grid-row: 1; }
    .main > :global(.side) { display: flex; position: absolute; left: 0; top: 0; bottom: 0; width: min(300px, 85%); z-index: 40; border-right: 1px solid var(--line); border-bottom: 0; transform: translateX(-102%); transition: transform .2s cubic-bezier(.2,.8,.2,1); box-shadow: var(--shadow); }
    .main.drawer > :global(.side) { transform: none; }
    .main.drawer > .scrim { display: block; position: absolute; inset: 0; z-index: 35; background: var(--scrim); }
  }

  /* ---- Concept A workspace: rail (Files over Branches) | Commits | Diff. Panels never move. ---- */
  .banners { display: flex; flex-direction: column; gap: 10px; }
  .banners:empty { display: none; }
  /* No banner: the empty first row still costs a row gap, so drop the top padding to keep one 10px margin above the panels. */
  .main.ws.nobanner { padding-top: 0; }
  .main.ws .stage { display: contents; }
  .main.ws .banners { grid-area: banner; }
  .main.ws > :global(.side) {
    display: flex; grid-area: branches; border: 1px solid var(--line2); border-radius: 10px;
  }
  .main.ws :global(.changes), .main.ws :global(.hwrap), .main.ws :global(.history) { display: contents; }
  .main.ws :global(.files) { grid-area: files; width: auto; min-width: 0; }
  .main.ws :global(.list-col) { grid-area: commits; min-width: 0; flex: none; }
  .main.ws :global(.diffwrap), .main.ws :global(.detail) { grid-area: diff; min-width: 0; }
  /* Compare mode swaps the Files, Commits and Diff panels for the comparison; the originals stay mounted (a half-typed commit survives). */
  .main.ws.cmp :global(.changes), .main.ws.cmp :global(.history), .main.ws.cmp :global(.hwrap) { display: none; }
  .main.ws.cmp.pane-commits :global(.diffwrap.cmpdiff) { display: flex; }
  .main.ws.pane-files :global(.detail), .main.ws.pane-commits :global(.diffwrap) { display: none; }
  @container app (max-width: 1000px) {
    .main.ws {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1.2fr);
      grid-template-rows: auto minmax(0, 1fr) minmax(0, 1fr);
      grid-template-areas: "banner banner" "files diff" "commits diff";
    }
    .main.ws > :global(.side) { position: absolute; grid-area: auto; }
  }
  /* Customized layout: every panel is placed freely inside one work-area cell (see WorkspaceCanvas). */
  @container app (min-width: 1001px) {
    .main.ws.custom {
      grid-template-columns: minmax(0, 1fr); grid-template-rows: auto minmax(0, 1fr); grid-template-areas: none;
    }
    .main.ws.custom .banners { grid-area: 1 / 1; }
    .main.ws.custom > :global(.side) { --x: var(--ws-branches-x); --y: var(--ws-branches-y); --w: var(--ws-branches-w); --h: var(--ws-branches-h); }
    .main.ws.custom :global(.files) { --x: var(--ws-files-x); --y: var(--ws-files-y); --w: var(--ws-files-w); --h: var(--ws-files-h); }
    .main.ws.custom :global(.list-col) { --x: var(--ws-commits-x); --y: var(--ws-commits-y); --w: var(--ws-commits-w); --h: var(--ws-commits-h); }
    .main.ws.custom :global(.diffwrap), .main.ws.custom :global(.detail) { --x: var(--ws-diff-x); --y: var(--ws-diff-y); --w: var(--ws-diff-w); --h: var(--ws-diff-h); }
    /* Cell fractions -> px with one uniform 10px gap between panels and none outside, so the outer margins never change. */
    .main.ws.custom > :global(.side), .main.ws.custom :global(.files), .main.ws.custom :global(.list-col), .main.ws.custom :global(.diffwrap), .main.ws.custom :global(.detail) {
      grid-area: 2 / 1 / -1 / -1; position: absolute; box-sizing: border-box; min-width: 0; min-height: 0; max-width: none; max-height: none; flex: none; margin: 0;
      left: calc(var(--x) * (100% + 10px)); top: calc(var(--y) * (100% + 10px)); width: calc(var(--w) * (100% + 10px) - 10px); height: calc(var(--h) * (100% + 10px) - 10px);
    }
  }
  .banner { display: flex; align-items: center; gap: 12px; min-height: 44px; border: 1px solid var(--line2); border-radius: 10px; padding: 6px 12px 6px 16px; background: linear-gradient(90deg, var(--amber-soft), transparent 70%); border-bottom: 1px solid var(--line); color: var(--ink); }
  .banner span { flex: 1; }
  .banner button:disabled { opacity: .45; cursor: default; }
  .banner button { height: 28px; padding: 0 11px; border: 1px solid var(--line2); border-radius: 7px; background: var(--panel); font-weight: 500; }
  .banner button:hover:not(:disabled) { background: var(--panel2); border-color: var(--line3); }
  .toast {
    position: fixed; left: 50%; bottom: 56px; transform: translateX(-50%); z-index: 60;
    background: var(--ink); color: var(--bg); padding: 9px 16px; border-radius: 99px; font-weight: 600; box-shadow: var(--shadow);
  }
</style>
