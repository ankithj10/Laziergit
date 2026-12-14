<script lang="ts">
  import { repo } from '../stores/repo.svelte';
  import RefPicker from './RefPicker.svelte';

  // Typed values apply on pick or Enter; the store holds what is actually being compared.
  let from = $state('');
  let to = $state('');
  $effect(() => {
    from = repo.compare?.from ?? '';
    to = repo.compare?.to ?? '';
  });

  const refs = $derived([...new Set([...repo.branches.map((b) => b.name), ...repo.tags.map((x) => x.name), 'HEAD'])]);

  function apply() {
    const f = from.trim();
    const t = to.trim();
    if (f && t) repo.compare = { from: f, to: t };
  }

  const r = $derived(repo.comparison);
  const ahead = $derived(r?.only_to.length ?? 0);
  const behind = $derived(r?.only_from.length ?? 0);
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<form class="cbar" role="group" aria-label="Comparison" onsubmit={(e) => { e.preventDefault(); apply(); }} onkeydown={(e) => { if (e.key === 'Escape') repo.endCompare(); }}>
  <span class="tag">Comparing</span>
  <span class="chip a">A</span>
  <RefPicker bind:value={from} options={refs} placeholder="A: branch, tag or commit" label="Compare A" onpick={apply} />
  <button type="button" class="swap" aria-label="Swap A and B" title="Swap A and B" onclick={() => repo.swapCompare()}>⇄</button>
  <span class="chip b">B</span>
  <RefPicker bind:value={to} options={refs} placeholder="B: branch, tag or commit" label="Compare B" onpick={apply} />
  <span class="sum">{#if r}B has {ahead} {ahead === 1 ? 'commit' : 'commits'} A lacks · A has {behind} B lacks · {r.files.length} {r.files.length === 1 ? 'file' : 'files'}{/if}</span>
  <button type="button" class="exit" onclick={() => repo.endCompare()}>Exit compare</button>
</form>

<style>
  .cbar { display: flex; align-items: center; gap: 8px; min-height: 44px; border: 1px solid var(--amber-line); border-radius: 10px; padding: 6px 10px 6px 14px; background: linear-gradient(90deg, var(--amber-soft), transparent 80%); }
  .tag { font: 600 10px var(--mono); letter-spacing: .1em; text-transform: uppercase; color: var(--amber); }
  .chip { width: 18px; height: 18px; border-radius: 5px; display: grid; place-items: center; font: 700 10px var(--mono); flex: none; }
  .chip.a { background: var(--cyan); color: var(--on-lane); }
  .chip.b { background: var(--amber); color: var(--on-amber); }
  .cbar :global(.rp) { flex: 0 1 230px; }
  .swap { width: 28px; height: 28px; border-radius: 7px; color: var(--dim); }
  .swap:hover { background: var(--hover); color: var(--ink); }
  .sum { flex: 1; min-width: 0; color: var(--dim); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .exit { height: 28px; padding: 0 11px; border: 1px solid var(--line2); border-radius: 7px; background: var(--panel); font-weight: 500; flex: none; }
  .exit:hover { background: var(--panel2); border-color: var(--line3); }
</style>
