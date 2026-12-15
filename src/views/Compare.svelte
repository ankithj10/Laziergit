<script lang="ts">
  import { onDestroy, onMount, tick } from 'svelte';
  import { errorMessage, ipc, type CommitEntry } from '../lib/ipc';
  import { registerAction } from '../lib/keymap/actions.svelte';
  import { repo } from '../lib/stores/repo.svelte';
  import { shortDate } from '../lib/time';
  import DiffView from '../lib/ui/DiffView.svelte';

  // Compare mode: the dashboard's Files, Commits and Diff panels switch to the A -> B comparison.
  // The panels reuse the workspace classes (.files, .list-col, .diffwrap), so grid and custom layouts place them unchanged.
  let filePath = $state<string | null>(null);
  let loading = $state(false);
  let seq = 0;

  $effect(() => {
    const c = repo.compare;
    const root = repo.root;
    void repo.historyRev;
    if (!c || !root) return;
    const mine = ++seq;
    loading = true;
    ipc.compare(root, c.from, c.to).then(
      (r) => {
        if (mine !== seq) return;
        repo.comparison = r;
        repo.compareError = null;
        if (!r.files.some((f) => f.path === filePath)) filePath = r.files[0]?.path ?? null;
        loading = false;
      },
      (e) => {
        if (mine !== seq) return;
        repo.comparison = null;
        repo.compareError = errorMessage(e);
        filePath = null;
        loading = false;
      },
    );
  });

  onDestroy(() => {
    seq++;
    repo.comparison = null;
    repo.compareError = null;
  });

  const result = $derived(repo.comparison);
  let listEl: HTMLElement | undefined = $state();

  async function pick(to: (i: number) => number) {
    const files = result?.files ?? [];
    const next = files[Math.max(0, Math.min(files.length - 1, to(files.findIndex((f) => f.path === filePath))))];
    if (!next) return;
    filePath = next.path;
    await tick();
    listEl?.querySelector<HTMLElement>('.f.sel')?.focus();
  }

  onMount(() => {
    const move = (id: string, title: string, keys: string[], to: (i: number) => number) =>
      registerAction({ id: `compare.${id}`, title: `Compare: ${title}`, keys, context: 'compare', hidden: true, enabled: () => !!result?.files.length, run: () => pick(to) });
    const offs = [
      move('next', 'select next file', ['arrowdown', 'j'], (i) => i + 1),
      move('prev', 'select previous file', ['arrowup', 'k'], (i) => i - 1),
      move('first', 'select first file', ['home'], () => 0),
      move('last', 'select last file', ['end'], () => Number.MAX_SAFE_INTEGER),
    ];
    return () => offs.forEach((o) => o());
  });
  const label = (c: CommitEntry) => `${c.oid.slice(0, 7)} · ${c.author} · ${shortDate(c.time)}`;
</script>

{#snippet commit(c: CommitEntry)}
  <div class="c" title={c.subject}><span class="sub">{c.subject}</span><span class="meta">{label(c)}</span></div>
{/snippet}

<div class="cmp">
  <div class="files" aria-label="Files that differ">
    <div class="fh"><span>Files that differ</span><span>{result?.files.length ?? ''}</span></div>
    <div class="list" data-ctx="compare" bind:this={listEl}>
      {#if repo.compareError}
        <div class="note err">{repo.compareError}</div>
      {:else if result}
        {#each result.files as f (f.path)}
          <button class="f" class:sel={filePath === f.path} title={f.path} onclick={() => (filePath = f.path)}>
            <span class="st {f.status}">{f.status}</span><span class="nm">{f.path}</span>
          </button>
        {/each}
        {#if result.files.length === 0}<div class="note">The trees are identical</div>{/if}
      {:else if loading}
        <div class="note">Comparing…</div>
      {/if}
    </div>
  </div>

  <div class="list-col" aria-label="Commits that differ">
    <div class="fh"><span>Commits</span></div>
    <div class="list">
      {#if result && repo.compare}
        <div class="gh"><span class="chip b">B</span>Only in {repo.compare.to}<span class="cnt">{result.only_to.length}</span></div>
        {#each result.only_to as c (c.oid)}{@render commit(c)}{/each}
        {#if result.only_to.length === 0}<div class="note">Nothing</div>{/if}
        <div class="gh"><span class="chip a">A</span>Only in {repo.compare.from}<span class="cnt">{result.only_from.length}</span></div>
        {#each result.only_from as c (c.oid)}{@render commit(c)}{/each}
        {#if result.only_from.length === 0}<div class="note">Nothing</div>{/if}
      {/if}
    </div>
  </div>

  <div class="diffwrap cmpdiff">
    {#if filePath && result && repo.root}
      <DiffView root={repo.root} spec={{ kind: 'compare', from: result.from, to: result.to, path: filePath }} />
    {:else}
      <div class="placeholder">
        <h3>{result && result.files.length === 0 ? 'Nothing differs' : 'Pick a file'}</h3>
        <p>{result && result.files.length === 0 ? 'Both sides have the same files.' : 'Select a file to see how it differs between A and B.'}</p>
      </div>
    {/if}
  </div>
</div>

<style>
  .cmp { display: contents; }
  .files, .list-col, .diffwrap { border: 1px solid var(--line2); border-radius: 10px; overflow: hidden; background: var(--panel); display: flex; flex-direction: column; min-height: 0; min-width: 0; }
  .diffwrap { flex: 1; justify-content: center; align-items: stretch; flex-direction: row; }
  .fh, .gh { padding: 8px 12px; font: 600 12px var(--ui); color: var(--ink); display: flex; justify-content: space-between; align-items: center; }
  .fh { height: 36px; margin-bottom: 2px; flex: none; }
  .gh { justify-content: flex-start; gap: 8px; font: 600 10px var(--mono); letter-spacing: .1em; text-transform: uppercase; color: var(--faint); padding-top: 12px; }
  .gh .cnt { margin-left: auto; }
  .chip { width: 16px; height: 16px; border-radius: 5px; display: grid; place-items: center; font: 700 9.5px var(--mono); letter-spacing: 0; }
  .chip.a { background: var(--cyan); color: var(--on-lane); }
  .chip.b { background: var(--amber); color: var(--on-amber); }
  .list { flex: 1; overflow: auto; padding: 4px 0; }
  .f { display: flex; align-items: center; gap: 9px; height: 28px; width: calc(100% - 12px); margin: 0 6px; padding: 0 10px; border-radius: 6px; color: var(--dim); text-align: left; }
  .f:hover { background: var(--hover); color: var(--ink); }
  .f.sel { background: var(--sel); color: var(--ink); }
  .nm { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; flex: 1; min-width: 0; }
  .st { font: 600 10px var(--mono); width: 14px; flex: none; text-align: center; }
  .st.M, .st.T { color: var(--amber); } .st.A, .st.R, .st.C { color: var(--green); } .st.D { color: var(--red); }
  .c { padding: 6px 14px; border-bottom: 1px solid var(--line); }
  .sub { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta { display: block; color: var(--faint); font: 10.5px var(--mono); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .cnt { font: 600 10px var(--mono); color: var(--faint); }
  .note { padding: 10px 14px; color: var(--faint); font-style: italic; }
  .note.err { color: var(--red); font-style: normal; }
  .placeholder { max-width: 380px; text-align: center; color: var(--dim); align-self: center; padding: 0 16px; }
  h3 { font: 600 18px var(--display); letter-spacing: -.01em; color: var(--ink); margin-bottom: 8px; }
</style>
