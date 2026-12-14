<script lang="ts">
  import { confirmDialog } from '../stores/confirm.svelte';
  const c = $derived(confirmDialog.current);

  function onkey(e: KeyboardEvent) {
    if (!c || !confirmDialog.acceptsKey(e)) return;
    if (e.key === 'Escape') confirmDialog.answer(false);
    if (e.key === 'Enter') confirmDialog.answer(true);
  }
</script>

<svelte:window onkeydown={onkey} />

{#if c}
  <div class="scrim" role="presentation" onclick={() => confirmDialog.answer(false)}>
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="dlg" role="alertdialog" aria-modal="true" aria-label={c.title} tabindex="-1" onclick={(e) => e.stopPropagation()}>
      <h3>{c.title}</h3>
      <p>{c.body}</p>
      <div class="acts">
        <button class="btn" onclick={() => confirmDialog.answer(false)}>Cancel <kbd>Esc</kbd></button>
        {#if c.choices}
          {#each c.choices as label, i (label)}
            <button class="btn" class:pri={i === 0} onclick={() => confirmDialog.pick(i)}>{label}{#if i === 0} <kbd>↵</kbd>{/if}</button>
          {/each}
        {:else}
          <button class="btn pri" class:danger={c.danger} onclick={() => confirmDialog.answer(true)}>{c.confirmLabel} <kbd>↵</kbd></button>
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .scrim { position: fixed; inset: 0; z-index: 80; background: rgba(0,0,0,.55); display: grid; place-items: center; }
  .dlg { width: 420px; background: var(--panel); border: 1px solid var(--line2); border-radius: 14px; padding: 22px; }
  h3 { font: 600 18px var(--display); letter-spacing: -.01em; margin-bottom: 8px; }
  p { color: var(--dim); margin-bottom: 18px; white-space: pre-wrap; }
  .acts { display: flex; justify-content: flex-end; gap: 10px; }
  .btn.danger { background: var(--red); border-color: var(--red); color: var(--on-red); }
  .btn kbd { color: inherit; background: none; border-color: rgba(128,128,128,.4); }
</style>
