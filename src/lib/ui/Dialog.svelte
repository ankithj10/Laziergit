<script lang="ts">
  import type { Snippet } from 'svelte';

  /** The frame shared by the "new …" popups: a headline field, a body and a row of key hints. */
  let { title, icon, onclose, field, children, hints }: { title: string; icon: string; onclose: () => void; field: Snippet; children: Snippet; hints: Snippet } = $props();
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="ov" onclick={onclose}>
  <div class="dlg" role="dialog" aria-label={title} tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === 'Escape' && onclose()}>
    <div class="top">
      <span class="ic">{icon}</span>
      {@render field()}
    </div>
    <div class="body">{@render children()}</div>
    <div class="foot">{@render hints()}</div>
  </div>
</div>

<style>
  .ov { position: fixed; inset: 0; z-index: 50; background: var(--scrim); display: flex; align-items: flex-start; justify-content: center; padding-top: 14vh; }
  .dlg { width: 520px; max-width: calc(100vw - 32px); border: 1px solid var(--line2); border-radius: 16px; background: var(--panel); box-shadow: 0 40px 100px -20px #000; overflow: hidden; }
  .top { display: flex; align-items: center; gap: 10px; padding: 0 20px; border-bottom: 1px solid var(--line); }
  .ic { color: var(--amber); font-family: var(--mono); font-size: 16px; }
  .top > :global(input) { flex: 1; min-width: 0; padding: 18px 0; background: none; border: 0; outline: 0; font: 500 17px var(--display); }
  .body { padding: 12px 20px 14px; display: grid; gap: 12px; }
  .body :global(.lbl) { font-size: 10.5px; color: var(--faint); text-transform: uppercase; letter-spacing: 0.07em; margin-bottom: 5px; }
  .body :global(.chips) { display: flex; gap: 6px; flex-wrap: wrap; }
  .body :global(.chip) { font: 11.5px var(--mono); background: var(--panel2); border: 1px solid var(--line2); color: var(--dim); border-radius: 6px; padding: 3px 9px; cursor: pointer; }
  .body :global(.chip:hover) { border-color: var(--line3); color: var(--ink); }
  .body :global(.chip.on) { color: var(--amber); border-color: var(--amber-line); background: var(--amber-soft); }
  .body :global(.base) { display: flex; align-items: center; gap: 10px; }
  .body :global(.base .lbl) { margin: 0; }
  .body :global(.base .chip) { cursor: default; }
  .body :global(.err) { color: var(--red); font-size: 12px; }
  .foot { display: flex; gap: 14px; padding: 9px 20px; border-top: 1px solid var(--line); background: var(--bg2); font-size: 11px; color: var(--faint); }
  .foot :global(kbd) { margin-right: 3px; }
</style>
