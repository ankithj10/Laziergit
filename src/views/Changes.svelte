<script lang="ts">
  import { onDestroy, onMount, tick, untrack } from 'svelte';
  import { pane } from '../lib/stores/pane.svelte';
  import { registerAction } from '../lib/keymap/actions.svelte';
  import type { DiffSpec, StatusEntry } from '../lib/ipc';
  import { fuzzyFilter } from '../lib/filter';
  import { glyph, group, splitPath } from '../lib/status';
  import { confirmDialog } from '../lib/stores/confirm.svelte';
  import { menu } from '../lib/stores/menu.svelte';
  import { t } from '../lib/i18n';
  import { repo } from '../lib/stores/repo.svelte';
  import { settings } from '../lib/settings/settings.svelte';
  import { errorMessage, ipc } from '../lib/ipc';
  import Icon from '../lib/ui/Icon.svelte';
  import Spinner from '../lib/ui/Spinner.svelte';
  import ConflictView from '../lib/ui/ConflictView.svelte';
  import DiffView from '../lib/ui/DiffView.svelte';

  type ChkState = 'none' | 'partial' | 'full';

  let summary = $state('');
  let description = $state('');
  let amend = $state(false);
  let noVerify = $state(false);
  let selected = $state<{ path: string } | null>(null);

  const groups = $derived(group(repo.status?.entries ?? []));
  let filter = $state('');
  // Filtering only hides rows in the list; counts and the commit box keep reflecting the real state.
  const shownConflicted = $derived(fuzzyFilter(groups.conflicted, filter, (e) => e.path));
  const shownFiles = $derived(
    fuzzyFilter((repo.status?.entries ?? []).filter((e) => !groups.conflicted.includes(e)), filter, (e) => e.path),
  );
  const total = $derived((repo.status?.entries ?? []).length);
  const canCommit = $derived(!repo.busy && (amend ? true : groups.staged.length > 0 && summary.trim().length > 0));

  const stateOf = (e: StatusEntry): ChkState => (!e.staged ? 'none' : e.unstaged ? 'partial' : 'full');
  const stateOfAll = (es: StatusEntry[]): ChkState => {
    const s = new Set(es.map(stateOf));
    return s.size === 1 ? [...s][0] : 'partial';
  };

  // One tree for the whole working tree. A directory's checkbox stages/unstages every file under it.
  type TreeRow =
    | { kind: 'dir'; key: string; path: string; name: string; depth: number; entries: StatusEntry[]; open: boolean }
    | { kind: 'file'; key: string; entry: StatusEntry; depth: number };
  type DirNode = { dirs: Map<string, DirNode>; files: StatusEntry[] };
  let collapsed = $state(new Set<string>());

  function toggleDir(key: string) {
    const next = new Set(collapsed);
    if (!next.delete(key)) next.add(key);
    collapsed = next;
  }

  function flatten(entries: StatusEntry[]): TreeRow[] {
    const root: DirNode = { dirs: new Map(), files: [] };
    for (const e of entries) {
      let node = root;
      for (const seg of e.path.split('/').slice(0, -1)) {
        let next = node.dirs.get(seg);
        if (!next) node.dirs.set(seg, (next = { dirs: new Map(), files: [] }));
        node = next;
      }
      node.files.push(e);
    }
    const under = (n: DirNode): StatusEntry[] => [...n.files, ...[...n.dirs.values()].flatMap(under)];
    const out: TreeRow[] = [];
    const walk = (node: DirNode, prefix: string, depth: number) => {
      for (const [seg, child] of [...node.dirs].sort(([a], [b]) => a.localeCompare(b))) {
        // Fold chains of single-child directories (a/b/c) into one row.
        let name = seg;
        let dir = child;
        while (dir.files.length === 0 && dir.dirs.size === 1) {
          const [[s, only]] = [...dir.dirs];
          name += '/' + s;
          dir = only;
        }
        const path = prefix + name;
        const key = `d:${path}`;
        const open = !collapsed.has(key);
        out.push({ kind: 'dir', key, path, name, depth, entries: under(dir), open });
        if (open) walk(dir, path + '/', depth + 1);
      }
      for (const e of [...node.files].sort((a, b) => a.path.localeCompare(b.path))) {
        out.push({ kind: 'file', key: `f:${e.path}`, entry: e, depth });
      }
    };
    walk(root, '', 0);
    return out;
  }

  const tree = $derived(flatten(shownFiles));

  function toggleEntries(es: StatusEntry[]) {
    if (stateOfAll(es) === 'full') return repo.unstage(es.filter((e) => e.staged).map((e) => e.path));
    return repo.stage(es.filter((e) => e.unstaged).map((e) => e.path));
  }

  // The diff shows what is left to stage when there is anything, otherwise what is staged.
  const spec = $derived.by((): DiffSpec | null => {
    const e = selected && (repo.status?.entries ?? []).find((x) => x.path === selected!.path);
    if (!e) return null;
    return { kind: e.unstaged || !e.staged ? 'unstaged' : 'staged', path: e.path };
  });

  // The selected conflicted file, if it is still in conflict.
  const conflictEntry = $derived(selected ? (groups.conflicted.find((e) => e.path === selected!.path) ?? null) : null);

  // Experimental: ask the chosen AI CLI to draft the message for what is staged.
  let drafting = $state(false);
  async function draftMessage() {
    const root = repo.root;
    if (!root || drafting || !groups.staged.length) return;
    const before = { summary, description };
    drafting = true;
    try {
      const s = await ipc.suggestCommitMessage(root, settings.data.aiProvider);
      if (repo.root !== root) return;
      if (summary !== before.summary || description !== before.description) {
        repo.notify('Draft discarded: you changed the message while it was being written');
        return;
      }
      summary = s.summary;
      description = s.description;
      repo.error = null;
    } catch (e) {
      if (repo.root === root) repo.error = errorMessage(e);
    } finally {
      drafting = false;
    }
  }

  async function commit() {
    if (!canCommit) return;
    const ok = amend
      ? await repo.amend(summary.trim(), description.trim(), noVerify)
      : await repo.commit(summary.trim(), description.trim(), noVerify);
    if (ok) {
      summary = '';
      description = '';
      amend = false;
      noVerify = false;
    }
  }

  // ---- keyboard: the rows in display order, and the actions that act on the selected one ----
  const visible = $derived<string[]>([
    ...shownConflicted.map((e) => e.path),
    ...tree.flatMap((r) => (r.kind === 'file' ? [r.entry.path] : [])),
  ]);

  // Always have a file selected while there are changes, so the diff column is never empty:
  // conflicts first, then what is left to stage. A file that goes away hands the cursor to its neighbour.
  let lastIdx = -1;
  let lastConflicts = 0;
  $effect(() => {
    const entries = repo.status?.entries ?? [];
    const vis = visible;
    const conflicts = groups.conflicted;
    pane.hasFile = entries.length > 0;
    untrack(() => {
      const newConflicts = conflicts.length > 0 && lastConflicts === 0;
      lastConflicts = conflicts.length;
      if (!entries.length) {
        selected = null;
        lastIdx = -1;
        return;
      }
      if (!newConflicts && selected && entries.some((e) => e.path === selected!.path)) {
        const i = vis.indexOf(selected.path);
        if (i >= 0) lastIdx = i;
        return;
      }
      let path: string | undefined;
      if (newConflicts || !selected || lastIdx < 0) {
        path = conflicts[0]?.path ?? vis.find((p) => entries.some((e) => e.path === p && (e.unstaged || !e.staged))) ?? vis[0];
      } else {
        path = vis[Math.min(lastIdx, vis.length - 1)];
      }
      if (path) selected = { path };
    });
  });
  onDestroy(() => (pane.hasFile = false));

  let summaryEl: HTMLInputElement | undefined = $state();
  let listEl: HTMLElement | undefined = $state();

  const indexOfSelected = () => (selected ? visible.indexOf(selected.path) : -1);

  async function pick(i: number) {
    const path = visible[Math.max(0, Math.min(visible.length - 1, i))];
    if (!path) return;
    selected = { path };
    await tick();
    [...(listEl?.querySelectorAll<HTMLElement>('.nm') ?? [])].find((el) => el.dataset.path === path)?.focus();
  }

  /** Run `fn` on the selected row, then keep the cursor at the same position. */
  async function onSelected(fn: (e: StatusEntry) => Promise<unknown> | unknown) {
    const at = indexOfSelected();
    const cur = selected && (repo.status?.entries ?? []).find((e) => e.path === selected!.path);
    if (!cur) return;
    await fn(cur);
    await pick(at);
  }

  async function amendStaged() {
    const ok = await confirmDialog.ask(t('cf.amendLast.title'), t('cf.amendLast.body'), { confirmLabel: t('cf.amendLast') });
    if (ok) await repo.amend('', '', false);
  }

  onMount(() => {
    const act = (id: string, title: string, keys: string[], run: () => unknown, o: { hint?: string; hidden?: boolean; enabled?: () => boolean } = {}) =>
      registerAction({ id: `files.${id}`, title: `Files: ${title}`, keys, context: 'files', hint: o.hint, hidden: o.hidden, enabled: o.enabled, run: () => void run() });
    const offs = [
      act('next', 'select next file', ['arrowdown', 'j'], () => pick(indexOfSelected() + 1), { hidden: true }),
      act('prev', 'select previous file', ['arrowup', 'k'], () => pick(Math.max(0, indexOfSelected() - 1)), { hidden: true }),
      act('first', 'select first file', ['home'], () => pick(0), { hidden: true }),
      act('last', 'select last file', ['end'], () => pick(visible.length - 1), { hidden: true }),
      act('toggle', 'stage or unstage the selected file', ['space'], () =>
        onSelected((e) => toggleEntries([e])), { hint: 'stage', enabled: () => !!selected && !conflictEntry }),
      act('all', 'stage all (or unstage all when everything is staged)', ['a'], () =>
        groups.unstaged.length ? repo.stage(groups.unstaged.map((e) => e.path)) : repo.unstage(groups.staged.map((e) => e.path)), { hint: 'stage all', enabled: () => groups.unstaged.length + groups.staged.length > 0 }),
      act('discard', 'discard changes to the selected file', ['d'], () => onSelected((e) => discard(e)), { hint: 'discard', enabled: () => !!spec && spec.kind === 'unstaged' && !conflictEntry }),
      act('commit', 'write the commit message', ['c'], () => summaryEl?.focus(), { hint: 'commit' }),
      act('amend', 'amend the last commit with the staged changes', ['A'], amendStaged, { hint: 'amend', enabled: () => groups.staged.length > 0 && !repo.busy }),
      act('stash', 'stash all changes', ['s'], () => repo.stashPush(''), { hint: 'stash', enabled: () => total > 0 && !repo.status?.operation }),
    ];
    return () => offs.forEach((o) => o());
  });

  async function discardDir(path: string, es: StatusEntry[]) {
    const targets = es.filter((e) => e.unstaged);
    if (!targets.length) return;
    const ok = await confirmDialog.ask(
      t('cf.discardDir.title'),
      t('cf.discardDir.body', { path, count: targets.length, untracked: targets.filter((e) => e.unstaged === 'untracked').length }),
      { confirmLabel: t('cf.discard'), danger: true },
    );
    if (ok) await repo.discard(targets.map((e) => e.path));
  }

  async function discard(e: StatusEntry) {
    const untracked = e.unstaged === 'untracked';
    const ok = await confirmDialog.ask(
      untracked ? t('cf.delUntracked.title') : t('cf.discard.title'),
      untracked ? t('cf.delUntracked.body', { path: e.path }) : t('cf.discard.body', { path: e.path }),
      { confirmLabel: untracked ? t('cf.delete') : t('cf.discard'), danger: true },
    );
    if (ok) await repo.discard([e.path]);
  }

  /** Right-click menu for a file or a folder (`path` ends in `/`): stash just it, or ignore it. */
  function pathMenu(ev: MouseEvent, path: string, es: StatusEntry[]) {
    ev.preventDefault();
    // Ignoring only matters for files git does not track yet; a tracked file stays tracked.
    const untracked = es.length > 0 && es.every((e) => e.unstaged === 'untracked');
    const why = untracked ? undefined : t('ch.ignore.tracked');
    menu.open({
      title: path,
      at: { x: ev.clientX, y: ev.clientY },
      items: [
        { label: t('ch.stashPath'), icon: 'stash', disabled: !!repo.status?.operation, run: () => repo.stashScoped('', 'all', [path]) },
        { separator: true },
        { label: t('ch.ignore'), icon: 'x', disabled: !untracked, title: why, run: () => repo.addIgnore([path], false) },
        { label: t('ch.ignoreLocal'), icon: 'x', disabled: !untracked, title: why, run: () => repo.addIgnore([path], true) },
      ],
    });
  }

  function onSummaryKey(e: KeyboardEvent) {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      void commit();
    }
  }
</script>

{#snippet box(state: ChkState, label: string, onclick: () => unknown)}
  <button class="chk" class:on={state !== 'none'} role="checkbox" aria-checked={state === 'partial' ? 'mixed' : state === 'full'} aria-label={label} {onclick}>
    {#if state === 'full'}
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="m4 8.4 2.6 2.6L12 5.4" /></svg>
    {:else if state === 'partial'}
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M4.5 8h7" /></svg>
    {/if}
  </button>
{/snippet}

{#snippet dirRow(r: Extract<TreeRow, { kind: 'dir' }>)}
  {@const st = stateOfAll(r.entries)}
  <div class="f d" role="presentation" style:padding-left="{8 + r.depth * 16}px" oncontextmenu={(ev) => pathMenu(ev, `${r.path}/`, r.entries)}>
    <button class="tw" class:open={r.open} aria-label={r.open ? `Collapse ${r.path}` : `Expand ${r.path}`} aria-expanded={r.open} onclick={() => toggleDir(r.key)}>
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d="m6 4 4 4-4 4" /></svg>
    </button>
    {@render box(st, st === 'full' ? `Unstage everything in ${r.path}` : `Stage everything in ${r.path}`, () => toggleEntries(r.entries))}
    <button class="nm dn" title={r.path} onclick={() => toggleDir(r.key)}>{r.name}</button>
    {#if r.entries.some((e) => e.unstaged)}
      <button class="x" title="Discard changes in this folder" aria-label="Discard changes in {r.path}" onclick={() => discardDir(r.path, r.entries)}>✕</button>
    {/if}
    <span class="cnt">{r.entries.length}</span>
  </div>
{/snippet}

{#snippet row(e: StatusEntry, depth: number = -1)}
  {@const k = e.unstaged || e.staged}
  {@const p = splitPath(e.path)}
  {@const st = stateOf(e)}
  <div class="f" role="presentation" class:sel={selected?.path === e.path} oncontextmenu={(ev) => pathMenu(ev, e.path, [e])} style:padding-left={depth >= 0 ? `${8 + depth * 16}px` : undefined}>
    {#if depth < 0}
      <span class="chk-sp" aria-hidden="true"></span>
    {:else}
      <span class="tw-sp" aria-hidden="true"></span>
      {@render box(st, st === 'full' ? `Unstage ${e.path}` : `Stage ${e.path}`, () => toggleEntries([e]))}
    {/if}
    <button class="nm" data-path={e.path} title={e.path} onclick={() => (selected = { path: e.path })}>
      {#if depth < 0}<span class="dir">{p.dir}</span>{/if}{p.name}
    </button>
    {#if e.unstaged && depth >= 0}
      <button class="x" title="Discard changes" aria-label="Discard {e.path}" onclick={() => discard(e)}>✕</button>
    {/if}
    {#if k}<span class="st {k}" title={k}>{glyph[k]}</span>{/if}
  </div>
{/snippet}

<div class="changes">
  <div class="files">
    <div class="fh"><span class="fl">
      {#if shownFiles.length}{@const st = stateOfAll(shownFiles)}{@render box(st, st === 'full' ? 'Unstage all changes' : 'Stage all changes', () => toggleEntries(shownFiles))}{/if}
      Working tree
    </span><span>{total} {total === 1 ? 'file' : 'files'}</span></div>
    {#if total > 0}
      <input class="ffilter" data-filter bind:value={filter} onkeydown={(e) => { if (e.key === 'Escape') { filter = ''; e.currentTarget.blur(); } }} placeholder="Filter files  ( / )" aria-label="Filter changed files" />
    {/if}
    <div class="list" data-ctx="files" bind:this={listEl}>
      {#if groups.conflicted.length}
        <div class="gh red">Conflicts · {shownConflicted.length}{filter.trim() ? ` of ${groups.conflicted.length}` : ''}</div>
        {#each shownConflicted as e (e.path)}{@render row(e)}{/each}
      {/if}
      {#each tree as r (r.key)}
        {#if r.kind === 'dir'}{@render dirRow(r)}{:else}{@render row(r.entry, r.depth)}{/if}
      {/each}
      {#if total === 0}<div class="clean">Working tree clean</div>{/if}
    </div>
    <div class="compose" class:open={!!(summary || description || amend || noVerify)}>
      <div class="row"><span class="mono lbl">STAGED</span><span class="mono num">{groups.staged.length} files</span></div>
      <div class="meter"><i style="width:{Math.min(100, (summary.length / 72) * 100)}%" class:over={summary.length > 50}></i></div>
      <div class="sumrow" class:has-ai={settings.data.aiCommit}>
        <input bind:this={summaryEl} bind:value={summary} onkeydown={onSummaryKey} placeholder="Summary" maxlength="72" aria-label="Commit summary" />
        {#if settings.data.aiCommit}
          <button class="ai" disabled={drafting || repo.busy || groups.staged.length === 0} onclick={draftMessage} title="Draft a commit message from the staged changes with AI (experimental)" aria-label="Draft commit message with AI (experimental)">
            {#if drafting}<Spinner size={15} />{:else}<Icon name="sparkle" size={16} />{/if}
          </button>
        {/if}
      </div>
      <textarea bind:value={description} placeholder="Description (optional)" aria-label="Commit description"></textarea>
      <label class="amend"><input type="checkbox" bind:checked={amend} /> Amend last commit{amend ? ' (empty summary keeps message)' : ''}</label>
      <label class="amend" title="Skip pre-commit and commit-msg hooks"><input type="checkbox" bind:checked={noVerify} /> Skip hooks (--no-verify)</label>
      <button class="btn pri commit" disabled={!canCommit} onclick={commit}>{amend ? 'Amend' : 'Commit'} <kbd>Ctrl ↵</kbd></button>
    </div>
  </div>
  <div class="diffwrap">
    {#if conflictEntry && repo.root}
      <ConflictView root={repo.root} entry={conflictEntry} rev={repo.statusRev} />
    {:else if spec && repo.root}
      <DiffView root={repo.root} {spec} rev={repo.statusRev} stageable />
    {:else}
      <div class="placeholder">
        <h3>Pick a file</h3>
        <p>Select a file on the left to see its changes. Click line numbers to pick lines, then stage just those.</p>
      </div>
    {/if}
  </div>
</div>

<style>
  .changes { flex: 1; display: flex; min-height: 0; }
  .files { flex: none; border: 1px solid var(--line2); border-radius: 10px; overflow: hidden; display: flex; flex-direction: column; background: var(--panel); min-height: 0; }
  .fh, .gh { padding: 8px 12px; font: 600 12px var(--ui); color: var(--ink); display: flex; justify-content: space-between; }
  .gh { font: 600 10px var(--mono); letter-spacing: .1em; text-transform: uppercase; color: var(--faint); }
  .fl { display: flex; align-items: center; gap: 9px; }
  .fh { height: 36px; align-items: center; margin-bottom: 2px; }
  .gh.red { color: var(--red); }
  .ffilter { margin: 0 12px 4px; height: 30px; background: var(--bg); border: 1px solid var(--line2); border-radius: 7px; padding: 0 10px; outline: 0; }
  .ffilter:focus { border-color: var(--amber-line); box-shadow: 0 0 0 3px var(--amber-soft); }
  .list { flex: 1; overflow: auto; padding: 4px 0; }
  .f { display: flex; align-items: center; gap: 9px; height: 28px; margin: 0 6px; padding: 0 10px; border-radius: 6px; color: var(--dim); }
  .f:hover { background: var(--hover); color: var(--ink); }
  .f.sel { background: var(--sel); color: var(--ink); }
  .nm { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; text-align: left; flex: 1; min-width: 0; }
  .dir { color: var(--faint); }
  .f.d { color: var(--ink); }
  .dn { font-weight: 500; }
  .cnt { font: 600 10px var(--mono); color: var(--faint); }
  .tw, .tw-sp { width: 16px; height: 16px; flex: none; display: grid; place-items: center; }
  .tw { padding: 0; color: var(--faint); border-radius: 4px; }
  .tw:hover { color: var(--ink); background: var(--hover); }
  .tw svg { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; transition: transform .12s; }
  .tw.open svg { transform: rotate(90deg); }
  .x { color: var(--faint); opacity: 0; padding: 0 4px; }
  .f:hover .x, .x:focus-visible { opacity: 1; }
  .x:hover { color: var(--red); }
  .st { font: 600 10px var(--mono); width: 16px; text-align: center; }
  .st.modified, .st.type_changed { color: var(--amber); }
  .st.added, .st.renamed, .st.copied { color: var(--green); }
  .st.deleted, .st.conflicted { color: var(--red); }
  .st.untracked { color: var(--faint); }
  .chk, .chk-sp { width: 16px; height: 16px; flex: none; }
  .chk { padding: 0; border-radius: 5px; border: 1.5px solid var(--line3); background: var(--bg); display: grid; place-items: center; transition: background .12s, border-color .12s; }
  .chk:hover { border-color: var(--green); }
  .chk:focus-visible { outline: 2px solid var(--green); outline-offset: 2px; }
  .chk.on { background: var(--green); border-color: var(--green); }
  .chk svg { width: 12px; height: 12px; fill: none; stroke: var(--on-green); stroke-width: 2.2; stroke-linecap: round; stroke-linejoin: round; }
  .clean { padding: 20px 16px; color: var(--faint); font-style: italic; }
  .compose { border-top: 1px solid var(--line); padding: 12px; background: var(--panel); display: flex; flex-direction: column; gap: 8px; }
  .compose input:not([type="checkbox"]), .compose textarea { width: 100%; background: var(--bg); border: 1px solid var(--line2); border-radius: 7px; padding: 8px 10px; outline: 0; resize: none; }
  .compose input:focus, .compose textarea:focus { border-color: var(--amber-line); box-shadow: 0 0 0 3px var(--amber-soft); }
  .compose textarea { height: 62px; }
  /* The AI button sits inside the right end of the summary field. */
  .sumrow { position: relative; }
  .sumrow.has-ai input:not([type="checkbox"]) { padding-right: 40px; }
  .ai { position: absolute; top: 50%; right: 5px; width: 28px; height: 28px; transform: translateY(-50%); display: grid; place-items: center; border-radius: 6px; color: var(--amber); transition: background .12s; }
  .ai:hover { background: var(--amber-soft); }
  .ai[disabled] { opacity: .35; pointer-events: none; }
  .compose:not(.open):not(:focus-within) textarea, .compose:not(.open):not(:focus-within) .amend { display: none; }
  .amend { display: flex; align-items: center; gap: 8px; color: var(--dim); font-size: 12px; }
  .row { display: flex; align-items: center; }
  .lbl { color: var(--faint); }
  .num { margin-left: auto; }
  .meter { height: 3px; background: var(--line); border-radius: 3px; overflow: hidden; }
  .meter i { display: block; height: 100%; background: var(--green); transition: width .2s; }
  .meter i.over { background: var(--amber); }
  .commit { justify-content: center; height: 32px; }
  .commit kbd { color: inherit; border-color: rgba(0,0,0,.25); background: none; opacity: .7; }
  .diffwrap { border: 1px solid var(--line2); border-radius: 10px; overflow: hidden; background: var(--panel); flex: 1; display: flex; justify-content: center; align-items: stretch; min-width: 0; min-height: 0; }
  .placeholder { max-width: 380px; text-align: center; color: var(--dim); align-self: center; }
  h3 { font: 600 18px var(--display); letter-spacing: -.01em; color: var(--ink); margin-bottom: 8px; }
</style>
