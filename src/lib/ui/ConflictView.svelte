<script lang="ts">
  import { errorMessage, ipc, type ConflictFile, type Resolution, type StatusEntry } from '../ipc';
  import { confirmDialog } from '../stores/confirm.svelte';
  import { t } from '../i18n';
  import { repo } from '../stores/repo.svelte';

  let { root, entry, rev = 0 }: { root: string; entry: StatusEntry; rev?: number } = $props();

  // XY codes where one side deleted the file: there are no markers to resolve, only a keep/delete decision.
  const deletedByOne = $derived(['DU', 'UD', 'DD', 'AU', 'UA'].includes(entry.xy));
  const deletedByUs = $derived(['DU', 'DD'].includes(entry.xy));

  let file = $state<ConflictFile | null>(null);
  let error = $state<string | null>(null);
  /** One choice per conflict block, in file order; `null` while undecided. */
  let choices = $state<(Resolution | null)[]>([]);
  let seq = 0;

  const blocks = $derived(file?.segments.flatMap((s) => (s.kind === 'block' ? [s] : [])) ?? []);
  const decided = $derived(choices.filter((c) => c !== null).length);

  $effect(() => {
    const mine = ++seq;
    void rev;
    if (deletedByOne) {
      file = null;
      error = null;
      return;
    }
    ipc.conflict(root, entry.path).then(
      (f) => {
        if (mine !== seq) return;
        const count = f.segments.filter((s) => s.kind === 'block').length;
        // Keep decisions across background refreshes unless the file itself changed shape.
        if (file?.path !== f.path || choices.length !== count) choices = Array(count).fill(null);
        file = f;
        error = null;
      },
      (e) => {
        if (mine === seq) {
          file = null;
          error = errorMessage(e);
        }
      },
    );
  });

  function choose(i: number, r: Resolution) {
    choices[i] = choices[i] === r ? null : r;
  }

  function setAll(r: Resolution) {
    choices = blocks.map((b) => (r === 'base' && b.base === null ? null : r));
  }

  function result(i: number): string | null {
    const b = blocks[i];
    switch (choices[i]) {
      case 'ours': return b.ours;
      case 'theirs': return b.theirs;
      case 'both': return b.ours + b.theirs;
      case 'base': return b.base;
      default: return null;
    }
  }

  async function apply() {
    if (decided !== blocks.length) return;
    await repo.resolveConflict(entry.path, choices as Resolution[]);
  }

  async function takeSide(side: 'ours' | 'theirs') {
    const ok = await confirmDialog.ask(
      t('cf.takeSide.title', { side }),
      t('cf.takeSide.body', { path: entry.path, side }),
      { confirmLabel: t('cf.takeSide', { side }), danger: true },
    );
    if (ok) await repo.resolveConflictSide(entry.path, side);
  }

  const keptLabel = $derived(
    entry.xy === 'DU' || entry.xy === 'DD' ? 'deleted in ours, changed in theirs' : 'changed in ours, deleted in theirs',
  );
</script>

<div class="cv" aria-label="Resolve conflicts in {entry.path}">
  <div class="head mono">
    <span class="path">{entry.path}</span>
    {#if file && blocks.length}
      <span class="prog">{decided}/{blocks.length} resolved</span>
    {/if}
  </div>

  {#if deletedByOne}
    <div class="deleted">
      <h3>Modify/delete conflict</h3>
      <p>{entry.path}: {entry.xy === 'DD' ? 'deleted on both sides' : keptLabel}.</p>
      <div class="acts">
        {#if entry.xy !== 'DD'}<button class="btn" onclick={() => repo.resolveDeleted(entry.path, true)}>Keep the file</button>{/if}
        <button class="btn" onclick={() => repo.resolveDeleted(entry.path, false)}>Delete the file</button>
      </div>
      {#if deletedByUs}<p class="hint">Keeping restores the version from the other branch.</p>{/if}
    </div>
  {:else if error}
    <div class="msg err">{error}</div>
    <div class="acts pad">
      <button class="btn" onclick={() => takeSide('ours')}>Take ours</button>
      <button class="btn" onclick={() => takeSide('theirs')}>Take theirs</button>
    </div>
  {:else if !file}
    <div class="msg">Loading…</div>
  {:else if blocks.length === 0}
    <div class="msg">No conflict markers left in this file. Stage it to mark it resolved.</div>
    <div class="acts pad"><button class="btn pri" onclick={() => repo.stage([entry.path])}>Stage file</button></div>
  {:else}
    <div class="bar">
      <button class="btn" onclick={() => setAll('ours')}>All ours</button>
      <button class="btn" onclick={() => setAll('theirs')}>All theirs</button>
      <button class="btn" onclick={() => setAll('both')}>All both</button>
      <span class="sp"></span>
      <button class="btn" onclick={() => takeSide('ours')} title="Replace the file with our version">Whole file: ours</button>
      <button class="btn" onclick={() => takeSide('theirs')} title="Replace the file with their version">Whole file: theirs</button>
      <button class="btn pri" disabled={decided !== blocks.length || repo.busy} onclick={apply}>Apply &amp; stage</button>
    </div>
    <div class="body mono">
      {#each file.segments as seg, si (si)}
        {#if seg.kind === 'text'}
          <pre class="ctx">{seg.text}</pre>
        {:else}
          {@const i = file.segments.slice(0, si).filter((s) => s.kind === 'block').length}
          <div class="block" class:done={choices[i] !== null}>
            <div class="opts">
              <span class="n">Conflict {i + 1}</span>
              {#each ['ours', 'theirs', 'both'] as const as r}
                <button class="opt" class:on={choices[i] === r} aria-pressed={choices[i] === r} onclick={() => choose(i, r)}>
                  {r === 'ours' ? `Ours (${seg.ours_label})` : r === 'theirs' ? `Theirs (${seg.theirs_label})` : 'Both'}
                </button>
              {/each}
              {#if seg.base !== null}
                <button class="opt" class:on={choices[i] === 'base'} aria-pressed={choices[i] === 'base'} onclick={() => choose(i, 'base')}>Base</button>
              {/if}
            </div>
            <div class="cols" class:three={seg.base !== null}>
              <div class="col ours" class:pick={choices[i] === 'ours' || choices[i] === 'both'}>
                <div class="lbl">ours · {seg.ours_label}</div><pre>{seg.ours}</pre>
              </div>
              {#if seg.base !== null}
                <div class="col base" class:pick={choices[i] === 'base'}><div class="lbl">base</div><pre>{seg.base}</pre></div>
              {/if}
              <div class="col theirs" class:pick={choices[i] === 'theirs' || choices[i] === 'both'}>
                <div class="lbl">theirs · {seg.theirs_label}</div><pre>{seg.theirs}</pre>
              </div>
            </div>
            {#if result(i) !== null}
              <div class="res"><div class="lbl">result</div><pre>{result(i)}</pre></div>
            {/if}
          </div>
        {/if}
      {/each}
    </div>
  {/if}
</div>

<style>
  .cv { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; }
  .head { padding: 10px 16px; border-bottom: 1px solid var(--line); color: var(--dim); display: flex; gap: 16px; align-items: center; }
  .path { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .prog { color: var(--amber); }
  .bar { display: flex; gap: 8px; padding: 8px 16px; border-bottom: 1px solid var(--line); flex-wrap: wrap; align-items: center; }
  .sp { flex: 1; }
  .body { flex: 1; overflow: auto; font: 12px/1.6 var(--mono); padding: 8px 0 24px; }
  pre { margin: 0; font: inherit; white-space: pre-wrap; overflow-wrap: anywhere; }
  .ctx { padding: 0 16px; color: var(--faint); }
  .block { margin: 8px 16px; border: 1px solid var(--line2); border-radius: 8px; overflow: hidden; }
  .block.done { border-color: var(--green); }
  .opts { display: flex; gap: 6px; padding: 6px 10px; background: var(--panel); align-items: center; flex-wrap: wrap; }
  .n { color: var(--faint); margin-right: auto; font-weight: 600; }
  .opt { font: 600 10px var(--mono); color: var(--dim); border: 1px solid var(--line2); border-radius: 6px; padding: 2px 8px; }
  .opt:hover { color: var(--ink); }
  .opt.on { background: var(--green); border-color: var(--green); color: var(--on-green); }
  .cols { display: grid; grid-template-columns: 1fr 1fr; }
  .cols.three { grid-template-columns: 1fr 1fr 1fr; }
  .col { padding: 6px 10px; min-width: 0; opacity: .75; }
  .col.pick { opacity: 1; }
  .ours { background: var(--add); }
  .theirs { background: var(--del); }
  .base { background: var(--panel); }
  .lbl { font: 600 9px var(--mono); letter-spacing: .12em; text-transform: uppercase; color: var(--faint); margin-bottom: 2px; }
  .res { padding: 6px 10px; border-top: 1px dashed var(--line2); }
  .msg { padding: 24px 16px; color: var(--faint); font-style: italic; }
  .msg.err { color: var(--red); font-style: normal; }
  .acts { display: flex; gap: 8px; }
  .acts.pad { padding: 0 16px; }
  .deleted { padding: 24px 16px; display: flex; flex-direction: column; gap: 10px; color: var(--dim); }
  .deleted h3 { font: 600 17px var(--display); letter-spacing: -.01em; color: var(--ink); }
  .hint { color: var(--faint); font-size: 12px; }
</style>
