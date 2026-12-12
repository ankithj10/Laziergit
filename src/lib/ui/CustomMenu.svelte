<script lang="ts">
  import { t } from '../i18n';
  import type { Selection } from '../ipc';
  import { integrations } from '../stores/integrations.svelte';

  let { context, selection = {} }: { context: 'files' | 'branches' | 'commits'; selection?: Selection } = $props();

  let open = $state(false);
  let box: HTMLElement | undefined = $state();
  const items = $derived(integrations.forContext(context));

  function run(i: (typeof items)[number]) {
    open = false;
    integrations.start(i.cmd, i.source, $state.snapshot(selection) as Selection);
  }

  function outside(e: MouseEvent) {
    if (open && box && !e.composedPath().includes(box)) open = false;
  }
</script>

<svelte:window onclick={outside} onkeydown={(e) => e.key === 'Escape' && (open = false)} />

{#if items.length}
  <span class="cm" bind:this={box}>
    <button class="btn" aria-haspopup="menu" aria-expanded={open} onclick={() => (open = !open)}>{t('cmd.menu')} ▾</button>
    {#if open}
      <div class="menu" role="menu">
        {#each items as i (i.source + i.cmd.id)}
          <button role="menuitem" onclick={() => run(i)}>
            {i.cmd.title}{#if i.source === 'repo'}<small class="mono">repo</small>{/if}
          </button>
        {/each}
      </div>
    {/if}
  </span>
{/if}

<style>
  .cm { position: relative; display: inline-block; }
  .cm .btn { padding: 4px 9px; font-size: 12px; }
  .menu { position: absolute; left: 0; top: calc(100% + 4px); z-index: 70; min-width: 220px; background: var(--panel); border: 1px solid var(--line2); border-radius: 10px; padding: 4px; box-shadow: 0 6px 18px rgba(0,0,0,.35); display: flex; flex-direction: column; }
  .menu button { display: flex; justify-content: space-between; gap: 12px; text-align: left; padding: 6px 10px; border-radius: 6px; color: var(--ink); font-size: 12px; }
  .menu button:hover { background: var(--panel2); }
  small { color: var(--faint); }
</style>
