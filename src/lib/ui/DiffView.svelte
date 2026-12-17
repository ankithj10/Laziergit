<script lang="ts">
  import type { Snippet } from 'svelte';
  import { formatBytes, inlineRows, intraLine, isImagePath, isSvgPath, mergeInline, splitRows, type InlineRow, type Seg } from '../diff/words';
  import { highlightHunk, languageFor, overlay, type Piece, type Tok } from '../diff/syntax';
  import { highlighter, loadHighlighter } from '../diff/highlighter.svelte';
  import { t } from '../i18n';
  import { errorMessage, ipc, type BlobDiff, type DiffSpec, type FileDiff, type HunkSelection } from '../ipc';
  import { settings } from '../settings/settings.svelte';
  import { confirmDialog } from '../stores/confirm.svelte';
  import { menu, type MenuItem } from '../stores/menu.svelte';
  import { integrations } from '../stores/integrations.svelte';
  import { repo } from '../stores/repo.svelte';
  import CustomMenu from './CustomMenu.svelte';
  import Icon from './Icon.svelte';

  let { root, spec, rev = 0, stageable = false, removable = false, onrewritten, expanded = false, onexpand, lead, extraMenu }: { root: string; spec: DiffSpec; rev?: number; stageable?: boolean; removable?: boolean; onrewritten?: () => void; expanded?: boolean; onexpand?: () => void; lead?: Snippet; extraMenu?: () => MenuItem[] } = $props();

  let diff = $state.raw<FileDiff | null>(null);
  let blob = $state.raw<BlobDiff | null>(null);
  let error = $state<string | null>(null);
  /** Why the difftool or editor did not start; shown beside the buttons so the diff stays visible. */
  let toolError = $state<string | null>(null);
  let seq = 0;
  /** Picked lines as `hunkIndex:lineIndex`. Cleared whenever the diff is re-fetched. */
  let picked = $state(new Set<string>());
  let lastPick: { h: number; i: number } | null = null;
  /** Message for the commit that picked lines are moved into. */
  let newMessage = $state('');
  let imgMode = $state<'side' | 'blend'>('side');
  let blend = $state(50);
  /** Show an SVG as rendered images instead of its text diff. */
  let svgView = $state(false);
  const showSvg = $derived(svgView && isSvgPath(spec.path) && !!diff && !diff.binary);

  const mode = $derived(settings.data.diffMode);
  /** Changed-word segments per hunk, per line index. The inline layout is made of them, so it ignores the "highlight changed words" setting. */
  const words = $derived<Map<number, Seg[]>[] | null>(
    diff && (settings.data.wordDiff || mode === 'inline') && !diff.binary ? diff.hunks.map((h) => intraLine(h.lines)) : null,
  );
  const noWords = new Map<number, Seg[]>();

  /** One line's worth of pieces for an inline `chg` row: old and new text interleaved, syntax classes kept. */
  function inlinePieces(hi: number, r: InlineRow) {
    const sa = words?.[hi]?.get(r.old!);
    const sb = words?.[hi]?.get(r.line);
    if (!sa || !sb) return [];
    const ta = syntax?.[hi]?.[r.old!];
    const tb = syntax?.[hi]?.[r.line];
    const a: Piece[] = ta?.length ? overlay(ta, sa) : sa.map((s) => ({ ...s, cls: '' }));
    const b: Piece[] = tb?.length ? overlay(tb, sb) : sb.map((s) => ({ ...s, cls: '' }));
    return mergeInline(a, b);
  }

  const lang = $derived(settings.data.syntaxHighlight ? languageFor(spec.path) : null);
  $effect(() => {
    if (lang) void loadHighlighter();
  });
  /** Hunks that are, or have been, near the viewport. Only these are highlighted, so a large diff costs what is on screen. */
  let seen = $state.raw<ReadonlySet<number>>(new Set([0]));
  /** Tokens already computed for the current diff; a new diff or language starts an empty one. */
  const tokenCache = $derived.by(() => {
    void diff;
    void lang;
    return new Map<number, Tok[][]>();
  });
  /** Syntax tokens per hunk, per line index; hunks not yet seen stay plain. */
  const syntax = $derived.by<Tok[][][] | null>(() => {
    if (!diff || !lang || diff.binary || !highlighter.ready) return null;
    const cache = tokenCache;
    return diff.hunks.map((h, i) => {
      if (!seen.has(i)) return [];
      let toks = cache.get(i);
      if (!toks) cache.set(i, (toks = highlightHunk(lang, h.lines) ?? []));
      return toks;
    });
  });

  /** Mark a hunk as seen when its header comes within a screen of the diff's scroll area. */
  function nearViewport(node: HTMLElement, hi: number) {
    if (typeof IntersectionObserver === 'undefined') return;
    let parent: HTMLElement | null = node.parentElement;
    while (parent && !/(auto|scroll)/.test(getComputedStyle(parent).overflowY)) parent = parent.parentElement;
    const io = new IntersectionObserver(
      (es) => {
        if (!es.some((e) => e.isIntersecting)) return;
        io.disconnect();
        if (!seen.has(hi)) seen = new Set(seen).add(hi);
      },
      { root: parent, rootMargin: '800px 0px' },
    );
    io.observe(node);
    return { destroy: () => io.disconnect() };
  }

  /** What the loaded diff was fetched for. Staging controls only appear when it matches what is selected now. */
  let loadedFor = $state<string | null>(null);
  const wantKey = $derived(JSON.stringify([spec, repo.diffContext, repo.diffIgnoreWs]));
  const staged = $derived(spec.kind === 'staged');
  // After switching a file between its unstaged and staged rows the controls would otherwise relabel at once
  // while still sitting on the previous diff's hunks.
  const canPick = $derived(
    stageable && (spec.kind === 'staged' || spec.kind === 'unstaged') && !repo.diffIgnoreWs && loadedFor === wantKey,
  );
  /** Lines of a commit's diff can be picked for removal from that commit. */
  const canRemove = $derived(removable && spec.kind === 'commit' && !repo.diffIgnoreWs && loadedFor === wantKey);
  const canSelect = $derived(canPick || canRemove);
  const changeable = (k: string) => k === 'add' || k === 'del';

  // `root={repo.root}` reads through to the whole status; deriving it re-fetches only when the path changes.
  const repoRoot = $derived(root);

  // Re-fetch when the target or the repo revision changes; ignore stale responses.
  $effect(() => {
    const mine = ++seq;
    const dir = repoRoot;
    const s = $state.snapshot(spec) as DiffSpec;
    void rev;
    const opts = { context: repo.diffContext, ignore_whitespace: repo.diffIgnoreWs };
    const key = JSON.stringify([s, opts.context, opts.ignore_whitespace]);
    ipc.diff(dir, s, opts).then(
      (d) => {
        if (mine === seq) {
          diff = d;
          seen = new Set([0]);
          loadedFor = key;
          error = null;
          picked = new Set();
          lastPick = null;
          blob = null;
          if (d.binary || isSvgPath(s.path)) {
            ipc.blobDiff(dir, s).then(
              (b) => {
                if (mine === seq) blob = b;
              },
              () => {},
            );
          }
        }
      },
      (e) => {
        if (mine === seq) {
          diff = null;
          loadedFor = null;
          error = errorMessage(e);
        }
      },
    );
  });

  function toggle(h: number, i: number, range: boolean) {
    if (!diff) return;
    const next = new Set(picked);
    const key = (n: number) => `${h}:${n}`;
    const on = !next.has(key(i));
    const [from, to] = range && lastPick?.h === h ? [Math.min(lastPick.i, i), Math.max(lastPick.i, i)] : [i, i];
    for (let n = from; n <= to; n++) {
      if (!changeable(diff.hunks[h].lines[n].kind)) continue;
      if (on) next.add(key(n));
      else next.delete(key(n));
    }
    picked = next;
    lastPick = { h, i };
  }

  /** Pick or unpick every line of an inline row (a merged row holds a removed and an added line). */
  function toggleRow(h: number, ids: number[], range: boolean) {
    if (range && lastPick?.h === h) {
      toggle(h, lastPick.i > ids[0] ? ids[0] : ids[ids.length - 1], true);
      return;
    }
    const on = !ids.every((n) => picked.has(`${h}:${n}`));
    const next = new Set(picked);
    for (const n of ids) {
      if (on) next.add(`${h}:${n}`);
      else next.delete(`${h}:${n}`);
    }
    picked = next;
    lastPick = { h, i: ids[ids.length - 1] };
  }

  function hunkLines(h: number): number[] {
    return diff!.hunks[h].lines.flatMap((l, i) => (changeable(l.kind) ? [i] : []));
  }

  function selectionFor(hunks: number[], all: boolean): HunkSelection[] {
    return hunks
      .map((h) => ({
        header: diff!.hunks[h].header,
        lines: all ? hunkLines(h) : hunkLines(h).filter((i) => picked.has(`${h}:${i}`)),
      }))
      .filter((s) => s.lines.length > 0);
  }

  const pickedCount = $derived(picked.size);

  async function apply(sel: HunkSelection[]) {
    if (await repo.applySelection(spec.path, sel, !staged)) picked = new Set();
  }

  async function removeFromCommit(sel: HunkSelection[]) {
    if (spec.kind !== 'commit') return;
    const n = sel.reduce((a, s) => a + s.lines.length, 0);
    const ok = await confirmDialog.ask(
      t('cf.rmLines.title'),
      t('cf.rmLines.body', { lines: t(n === 1 ? 'cf.changedLines.one' : 'cf.changedLines.many', { n }), path: spec.path }),
      { confirmLabel: t('cf.remove'), danger: true },
    );
    if (ok && (await repo.removeFromCommit(spec.oid, spec.path, sel))) {
      picked = new Set();
      onrewritten?.();
    }
  }

  async function movePatch(sel: HunkSelection[], toCommit: boolean) {
    if (spec.kind !== 'commit') return;
    const msg = newMessage.trim();
    if (toCommit && !msg) return;
    const n = sel.reduce((a, s) => a + s.lines.length, 0);
    const where = toCommit ? t('cf.mvLines.toCommit') : t('cf.mvLines.toIndex');
    const ok = await confirmDialog.ask(
      t('cf.mvLines.title'),
      t('cf.mvLines.body', { lines: t(n === 1 ? 'cf.changedLines.one' : 'cf.changedLines.many', { n }), path: spec.path, where }),
      { confirmLabel: t('cf.move') },
    );
    if (ok && (await repo.movePatch(spec.oid, spec.path, sel, toCommit ? msg : null))) {
      picked = new Set();
      newMessage = '';
      onrewritten?.();
    }
  }

  async function openDifftool() {
    try {
      await ipc.difftool(root, $state.snapshot(spec) as DiffSpec);
      toolError = null;
    } catch (e) {
      toolError = errorMessage(e);
    }
  }

  /** Line to open the editor at: the first picked line, else the first change. */
  function editorLine(): number | null {
    if (!diff) return null;
    let first: number | null = null;
    for (let h = 0; h < diff.hunks.length; h++) {
      for (let i = 0; i < diff.hunks[h].lines.length; i++) {
        const l = diff.hunks[h].lines[i];
        if (!changeable(l.kind)) continue;
        const no = l.new_no ?? l.old_no;
        if (picked.has(`${h}:${i}`)) return no;
        if (first === null) first = no;
      }
    }
    return first;
  }

  async function openEditor() {
    try {
      await integrations.openInEditor(spec.path, editorLine());
      toolError = null;
    } catch (e) {
      toolError = errorMessage(e);
    }
  }

  function setMode(m: 'unified' | 'split' | 'inline') {
    settings.update({ diffMode: m });
  }

  /** The compact bar's "more" menu: everything the full header shows as buttons and fields. */
  function moreMenu(e: MouseEvent) {
    const check = (on: boolean) => (on ? '✓ ' : '');
    const custom = integrations.forContext('files');
    menu.toggle({
      at: e.currentTarget as HTMLElement,
      items: [
        ...(extraMenu?.() ?? []),
        { label: t('diff.editor'), icon: 'pencil', title: t('diff.editorTitle'), run: openEditor },
        { label: t('diff.difftool'), icon: 'external', run: openDifftool },
        ...custom.map((i): MenuItem => ({ label: i.cmd.title, icon: 'terminal', run: () => integrations.start(i.cmd, i.source, $state.snapshot(selection)) })),
        ...(diff && !diff.binary && isSvgPath(spec.path) ? [{ label: check(svgView) + t('diff.svgImage'), icon: 'eye' as const, run: () => (svgView = !svgView) }] : []),
        { header: t('diff.context') },
        ...[0, 3, 10, 25].map((n): MenuItem => ({ label: check(repo.diffContext === n) + n, run: () => (repo.diffContext = n) })),
        { separator: true },
        { label: check(repo.diffIgnoreWs) + t('diff.ignoreWs'), run: () => (repo.diffIgnoreWs = !repo.diffIgnoreWs) },
      ],
    });
  }

  const sigil = { context: ' ', add: '+', del: '-', meta: '' } as const;
  const sizeLabel = $derived(
    blob ? t('diff.binarySizes', { old: blob.old_size == null ? '—' : formatBytes(blob.old_size), new: blob.new_size == null ? '—' : formatBytes(blob.new_size) }) : '',
  );
  const selection = $derived({ file: spec.path, ...(spec.kind === 'commit' ? { commit: spec.oid } : {}) });
</script>

{#snippet txt(hi: number, li: number, text: string)}
  {@const segs = words?.[hi]?.get(li)}
  {@const toks = syntax?.[hi]?.[li]}
  {#if toks?.length}
    {#each segs ? overlay(toks, segs) : toks as p}<span class={p.cls} class:wd={'changed' in p && p.changed}>{p.text}</span>{/each}
  {:else if segs}{#each segs as s}<span class:wd={s.changed}>{s.text}</span>{/each}{:else}{text}{/if}
{/snippet}

{#snippet num(hi: number, li: number, kind: string, n: number | null)}
  {#if canSelect && changeable(kind)}
    <button class="no pick" aria-pressed={picked.has(`${hi}:${li}`)} aria-label="Select line {n}" title="Click to select; shift-click for a range" onclick={(e) => toggle(hi, li, e.shiftKey)}>{n ?? ''}</button>
  {:else}
    <span class="no">{n ?? ''}</span>
  {/if}
{/snippet}

{#snippet images()}
  {#if blob && (isImagePath(spec.path) || isSvgPath(spec.path)) && (blob.old || blob.new)}
    <div class="seg imgmode" role="group" aria-label="Image comparison">
      <button class:on={imgMode === 'side'} aria-pressed={imgMode === 'side'} onclick={() => (imgMode = 'side')}>{t('diff.imageSide')}</button>
      <button class:on={imgMode === 'blend'} aria-pressed={imgMode === 'blend'} disabled={!blob.old || !blob.new} onclick={() => (imgMode = 'blend')}>{t('diff.imageBlend')}</button>
    </div>
    {#if imgMode === 'blend' && blob.old && blob.new}
      <div class="blend">
        <div class="stack checker">
          <img src={blob.old} alt={t('diff.imageOld')} />
          <img class="over" style:opacity={blend / 100} src={blob.new} alt={t('diff.imageNew')} />
        </div>
        <input type="range" min="0" max="100" bind:value={blend} aria-label={t('diff.imageBlend')} />
      </div>
    {:else}
      <div class="pair">
        <figure>
          <figcaption class="mono">{t('diff.imageOld')}{blob.old_size != null ? ` · ${formatBytes(blob.old_size)}` : ''}</figcaption>
          {#if blob.old}<div class="checker"><img src={blob.old} alt={t('diff.imageOld')} /></div>{:else}<div class="none">—</div>{/if}
        </figure>
        <figure>
          <figcaption class="mono">{t('diff.imageNew')}{blob.new_size != null ? ` · ${formatBytes(blob.new_size)}` : ''}</figcaption>
          {#if blob.new}<div class="checker"><img src={blob.new} alt={t('diff.imageNew')} /></div>{:else}<div class="none">—</div>{/if}
        </figure>
      </div>
    {/if}
  {:else if blob?.too_large}
    <div class="msg">{t('diff.imageTooLarge')}</div>
  {:else}
    <div class="msg">{t('diff.noPreview')}</div>
  {/if}
{/snippet}

{#snippet lineActions()}
    {#if canPick && pickedCount > 0 && diff}
      <button class="btn" onclick={() => apply(selectionFor(diff!.hunks.map((_, i) => i), false))}>
        {staged ? 'Unstage' : 'Stage'} {pickedCount} {pickedCount === 1 ? 'line' : 'lines'}
      </button>
    {/if}
    {#if canRemove && pickedCount > 0 && diff}
      <button class="btn" onclick={() => removeFromCommit(selectionFor(diff!.hunks.map((_, i) => i), false))}>
        Remove {pickedCount} {pickedCount === 1 ? 'line' : 'lines'} from commit
      </button>
      <button class="btn" title="Cut the picked lines out of the commit and stage them" onclick={() => movePatch(selectionFor(diff!.hunks.map((_, i) => i), false), false)}>
        To index
      </button>
      <input class="msg-in" placeholder="Message for a new commit" aria-label="New commit message" bind:value={newMessage} />
      <button class="btn" disabled={!newMessage.trim()} title="Cut the picked lines into a new commit right after this one" onclick={() => movePatch(selectionFor(diff!.hunks.map((_, i) => i), false), true)}>
        To new commit
      </button>
    {/if}
{/snippet}

{#snippet layoutControls()}
    {#if !diff?.binary && !showSvg}
      <span class="seg" role="group" aria-label="Diff layout">
        <button class:on={mode === 'unified'} aria-pressed={mode === 'unified'} onclick={() => setMode('unified')}>{t('diff.unified')}</button>
        <button class:on={mode === 'split'} aria-pressed={mode === 'split'} onclick={() => setMode('split')}>{t('diff.split')}</button>
        <button class:on={mode === 'inline'} aria-pressed={mode === 'inline'} title={t('diff.inlineTitle')} onclick={() => setMode('inline')}>{t('diff.inline')}</button>
      </span>
      <button class="btn wrapbtn" class:on={settings.data.wrapDiff} aria-pressed={settings.data.wrapDiff} title={t('diff.wrapTitle')} onclick={() => settings.update({ wrapDiff: !settings.data.wrapDiff })}>{t('diff.wrap')}</button>
    {/if}
{/snippet}

{#snippet expandButton()}
    {#if onexpand}
      {@const label = expanded ? t('diff.collapseTitle') : t('diff.expandTitle')}
      <button class="ib xs" aria-pressed={expanded} aria-label={label} title={label} onclick={onexpand}><Icon name={expanded ? 'collapse' : 'expand'} size={14} /></button>
    {/if}
{/snippet}

<div class="diff" aria-label="Diff of {spec.path}">
  {#if lead}
    <div class="head compact">
      {@render lead()}
      {@render layoutControls()}
      <button class="ib xs" aria-haspopup="menu" aria-label={t('diff.more')} title={t('diff.more')} onclick={moreMenu}><Icon name="more" size={14} /></button>
      {@render expandButton()}
    </div>
    {#if (canPick || canRemove) && pickedCount > 0}<div class="head picks">{@render lineActions()}</div>{/if}
  {:else}
  <div class="head mono">
    <span class="path">{spec.path}</span>
    {@render lineActions()}
    {#if diff && !diff.binary && isSvgPath(spec.path)}
      <span class="seg" role="group" aria-label={t('diff.svgView')}>
        <button class:on={!svgView} aria-pressed={!svgView} onclick={() => (svgView = false)}>{t('diff.svgText')}</button>
        <button class:on={svgView} aria-pressed={svgView} onclick={() => (svgView = true)}>{t('diff.svgImage')}</button>
      </span>
    {/if}
    {@render layoutControls()}
    <CustomMenu context="files" {selection} />
    <button class="btn" title={t('diff.editorTitle')} onclick={openEditor}>{t('diff.editor')}</button>
    <button class="btn" title="Open this file in your configured git difftool" onclick={openDifftool}>{t('diff.difftool')}</button>
    <label class="opt" title="Lines of context around each change">
      Context
      <select bind:value={repo.diffContext} aria-label="Diff context lines">
        {#each [0, 3, 10, 25] as n}<option value={n}>{n}</option>{/each}
      </select>
    </label>
    <label class="opt" title="Ignore whitespace changes">
      <input type="checkbox" bind:checked={repo.diffIgnoreWs} /> Ignore whitespace
    </label>
    {@render expandButton()}
  </div>
  {/if}
  {#if toolError}<div class="msg err" role="alert">{toolError}</div>{/if}
  {#if error}
    <div class="msg err">{error}</div>
  {:else if !diff}
    <div class="msg">Loading…</div>
  {:else if diff.binary}
    <div class="bin">
      <div class="binhead mono">{t('diff.binary')}{#if blob && (blob.old_size != null || blob.new_size != null)}{' · '}{sizeLabel}{/if}</div>
      {@render images()}
    </div>
  {:else if showSvg}
    <div class="bin">{@render images()}</div>
  {:else if diff.hunks.length === 0}
    <div class="msg">No textual changes</div>
  {:else}
    <div class="body" class:split={mode === 'split'} class:wrap={settings.data.wrapDiff}>
      <!-- A new diff rebuilds the hunks, so each header's viewport observer starts afresh. -->
      {#key diff}
      {#each diff.hunks as h, hi}
        <div class="hh" use:nearViewport={hi}>
          <span class="ht">{h.header}</span>
          {#if canPick}
            <button class="hb" onclick={() => apply(selectionFor([hi], true))}>{staged ? 'Unstage hunk' : 'Stage hunk'}</button>
          {:else if canRemove}
            <button class="hb" onclick={() => removeFromCommit(selectionFor([hi], true))}>Remove hunk from commit</button>
          {/if}
        </div>
        {#if mode === 'split'}
          {#each splitRows(h.lines) as row}
            {#if row.meta}
              <div class="ln meta"><span class="tx">{h.lines[row.left!].text}</span></div>
            {:else}
              {@const L = row.left === null ? null : h.lines[row.left]}
              {@const R = row.right === null ? null : h.lines[row.right]}
              <div class="sr">
                <div class="half {L ? L.kind : 'blank'}" class:picked={row.left !== null && picked.has(`${hi}:${row.left}`)}>
                  {#if L}{@render num(hi, row.left!, L.kind, L.old_no)}<span class="sg">{sigil[L.kind]}</span><span class="tx">{@render txt(hi, row.left!, L.text)}</span>{/if}
                </div>
                <div class="half {R ? R.kind : 'blank'}" class:picked={row.right !== null && picked.has(`${hi}:${row.right}`)}>
                  {#if R}{@render num(hi, row.right!, R.kind, R.new_no)}<span class="sg">{sigil[R.kind]}</span><span class="tx">{@render txt(hi, row.right!, R.text)}</span>{/if}
                </div>
              </div>
            {/if}
          {/each}
        {:else if mode === 'inline'}
          {#each inlineRows(h.lines, words?.[hi] ?? noWords) as r}
            {@const l = h.lines[r.line]}
            {#if r.kind === 'meta'}
              <div class="ln meta"><span class="tx">{l.text}</span></div>
            {:else}
              {@const ids = r.kind === 'chg' ? [r.old!, r.line] : [r.line]}
              {@const oldNo = (r.kind === 'chg' ? h.lines[r.old!] : l).old_no}
              <div class="ln i{r.kind}" class:picked={ids.some((n) => picked.has(`${hi}:${n}`))}>
                {#if canSelect && r.kind !== 'ctx'}
                  <button class="no pick" aria-pressed={ids.every((n) => picked.has(`${hi}:${n}`))} aria-label="Select line {l.new_no ?? oldNo}" title="Click to select; shift-click for a range" onclick={(e) => toggleRow(hi, ids, e.shiftKey)}>{oldNo ?? ''}</button>
                  <button class="no pick" tabindex="-1" aria-hidden="true" onclick={(e) => toggleRow(hi, ids, e.shiftKey)}>{l.new_no ?? ''}</button>
                {:else}
                  <span class="no">{oldNo ?? ''}</span><span class="no">{l.new_no ?? ''}</span>
                {/if}
                <span class="sg">{r.kind === 'chg' ? '~' : sigil[l.kind]}</span>
                <span class="tx">{#if r.kind === 'chg'}{#each inlinePieces(hi, r) as p}<span class="{p.cls} {p.op === 'same' ? '' : `iw ${p.op}`}">{p.text}</span>{/each}{:else if r.kind === 'ctx'}{@render txt(hi, r.line, l.text)}{:else}<span class="iw {r.kind}">{@render txt(hi, r.line, l.text)}</span>{/if}</span>
              </div>
            {/if}
          {/each}
        {:else}
          {#each h.lines as l, li}
            <div class="ln {l.kind}" class:picked={picked.has(`${hi}:${li}`)}>
              {#if canSelect && changeable(l.kind)}
                <button class="no pick" aria-pressed={picked.has(`${hi}:${li}`)} aria-label="Select line {l.new_no ?? l.old_no}" title="Click to select; shift-click for a range" onclick={(e) => toggle(hi, li, e.shiftKey)}>{l.old_no ?? ''}</button>
                <button class="no pick" tabindex="-1" aria-hidden="true" onclick={(e) => toggle(hi, li, e.shiftKey)}>{l.new_no ?? ''}</button>
              {:else}
                <span class="no">{l.old_no ?? ''}</span><span class="no">{l.new_no ?? ''}</span>
              {/if}
              <span class="sg">{sigil[l.kind]}</span><span class="tx">{@render txt(hi, li, l.text)}</span>
            </div>
          {/each}
        {/if}
      {/each}
      {/key}
      {#if diff.truncated}<div class="msg">Diff truncated at 5000 lines</div>{/if}
    </div>
  {/if}
</div>

<style>
  .diff { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; }
  .head { font: 12.5px var(--ui); min-height: 46px; padding: 7px 12px 7px 16px; border-bottom: 1px solid var(--line); color: var(--dim); display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .head .btn { height: 26px; padding: 0 9px; font-size: 12px; }
  .head.compact { padding: 7px 10px; gap: 6px; background: var(--bg2); }
  .head.picks { min-height: 0; padding: 6px 10px; }
  .wrapbtn.on { color: var(--amber); border-color: var(--amber-line); }
  .path { flex: 1; min-width: 120px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font: 500 11.5px var(--mono); color: var(--ink); }
  .opt { display: flex; align-items: center; gap: 6px; font-size: 11px; white-space: nowrap; }
  .msg-in { background: var(--bg); color: var(--ink); border: 1px solid var(--line2); border-radius: 6px; padding: 2px 6px; font-size: 11px; width: 180px; }
  .opt select { height: 26px; background: var(--bg); color: var(--ink); border: 1px solid var(--line2); border-radius: 6px; padding: 0 4px; }
  .body { flex: 1; overflow: auto; font: 12px/1.6 var(--mono); padding-bottom: 20px; }
  .hh { display: flex; align-items: center; gap: 10px; min-height: 32px; padding: 3px 10px 3px 16px; color: var(--cyan); background: var(--bg2); border-block: 1px solid var(--line); position: sticky; top: 0; z-index: 1; }
  .ht { flex: 1; }
  .hb { height: 24px; padding: 0 9px; font: 500 11.5px var(--ui); color: var(--dim); background: var(--panel); border: 1px solid var(--line2); border-radius: 6px; }
  .hb:hover { color: var(--ink); border-color: var(--line3); background: var(--panel2); }
  .no.pick { cursor: pointer; }
  .no.pick:hover { color: var(--green); }
  .ln.picked, .half.picked { box-shadow: inset 3px 0 0 var(--amber); background: var(--amber-soft); }
  .ln { display: flex; white-space: pre; min-width: max-content; }
  .no { width: 44px; text-align: right; padding-right: 8px; color: var(--faint); user-select: none; flex: none; }
  .sg { width: 18px; text-align: center; color: var(--faint); user-select: none; flex: none; }
  .ln.add, .half.add { background: var(--add); }
  .ln.add .sg, .half.add .sg { color: var(--green); }
  .ln.del, .half.del { background: var(--del); }
  .ln.del .sg, .half.del .sg { color: var(--red); }
  .ln.meta { color: var(--faint); font-style: italic; }
  .wd { border-radius: 2px; }
  .add .wd { background: color-mix(in srgb, var(--green) 38%, transparent); }
  .del .wd { background: color-mix(in srgb, var(--red) 38%, transparent); }
  /* Inline layout: no line backgrounds, only the changed text is marked. */
  .ln.ichg .sg { color: var(--amber); }
  .ln.iadd .sg { color: var(--green); }
  .ln.idel .sg { color: var(--red); }
  .iw { border-radius: 3px; }
  .iw.add { background: color-mix(in srgb, var(--green) 34%, transparent); }
  .iw.del { background: color-mix(in srgb, var(--red) 32%, transparent); text-decoration: line-through; text-decoration-color: color-mix(in srgb, var(--red) 70%, transparent); }
  .ln.iadd .iw.add { background: color-mix(in srgb, var(--green) 18%, transparent); }
  .ln.idel .iw.del { background: color-mix(in srgb, var(--red) 16%, transparent); }
  .sr { display: grid; grid-template-columns: 1fr 1fr; min-width: max-content; }
  .half { display: flex; white-space: pre; min-width: 0; border-right: 1px solid var(--line); }
  .half.blank { background: repeating-linear-gradient(135deg, transparent 0 6px, var(--panel) 6px 12px); }
  .body.split .half .tx { overflow: hidden; }
  /* Wrapped: rows fit the panel and long lines break inside their own column. */
  .body.wrap .ln, .body.wrap .sr { min-width: 0; }
  .body.wrap .sr { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
  .body.wrap .tx { flex: 1; min-width: 0; white-space: pre-wrap; overflow-wrap: anywhere; }
  .msg { padding: 24px 16px; color: var(--faint); font-style: italic; }
  .msg.err { color: var(--red); font-style: normal; }
  .bin { flex: 1; overflow: auto; padding: 14px 16px; display: flex; flex-direction: column; gap: 12px; }
  .binhead { color: var(--dim); }
  .imgmode { align-self: flex-start; }
  .pair { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; }
  figure { margin: 0; min-width: 0; }
  figcaption { color: var(--faint); margin-bottom: 6px; }
  .checker { background: conic-gradient(var(--panel) 25%, var(--panel2) 0 50%, var(--panel) 0 75%, var(--panel2) 0) 0 0 / 16px 16px; border: 1px solid var(--line); border-radius: 8px; padding: 8px; display: inline-block; max-width: 100%; }
  .checker img { display: block; max-width: 100%; max-height: 50vh; image-rendering: auto; }
  .none { color: var(--faint); padding: 24px; border: 1px dashed var(--line2); border-radius: 8px; text-align: center; }
  .blend { display: flex; flex-direction: column; gap: 8px; align-items: flex-start; }
  .stack { position: relative; }
  .stack .over { position: absolute; left: 8px; top: 8px; }
  .blend input { width: 260px; accent-color: var(--amber); }
</style>
