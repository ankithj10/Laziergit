<script lang="ts">
  import { formatKey } from '../keymap/bindings';
  import { fuzzyScore, keymap, listActions } from '../keymap/actions.svelte';

  let { onclose }: { onclose: () => void } = $props();
  let query = $state('');
  let sel = $state(0);

  const items = $derived(
    listActions()
      .filter((a) => !a.hidden)
      .map((a) => ({ a, s: fuzzyScore(query, a.title) }))
      .filter((x) => x.s >= 0)
      .sort((x, y) => y.s - x.s)
      .map((x) => x.a),
  );

  $effect(() => {
    query;
    sel = 0;
  });

  function run(i: number) {
    const a = items[i];
    if (!a) return;
    onclose();
    // Run after the current key/click event has finished dispatching, so the keystroke that picked
    // the action can never also answer a confirmation dialog the action opens.
    setTimeout(() => void a.run(), 0);
  }

  function onkey(e: KeyboardEvent) {
    if (e.key === 'Escape') onclose();
    else if (e.key === 'ArrowDown') {
      sel = Math.min(sel + 1, items.length - 1);
      e.preventDefault();
    } else if (e.key === 'ArrowUp') {
      sel = Math.max(sel - 1, 0);
      e.preventDefault();
    } else if (e.key === 'Enter') run(sel);
  }

  function focus(node: HTMLElement) {
    node.focus();
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="ov" onclick={onclose}>
  <div class="pal" role="dialog" aria-label="Command palette" tabindex="-1" onclick={(e) => e.stopPropagation()}>
    <input use:focus bind:value={query} onkeydown={onkey} placeholder="Do anything…" aria-label="Search actions" />
    <ul role="listbox">
      {#each items as a, i}
        <li role="option" aria-selected={i === sel} class:sel={i === sel} class:dng={a.danger} onclick={() => run(i)}>
          {a.title}
          <small>{#each keymap.keysOf(a) as k}<kbd>{formatKey(k)}</kbd>{/each}</small>
        </li>
      {:else}
        <li class="none">No matching action</li>
      {/each}
    </ul>
  </div>
</div>

<style>
  .ov { position: fixed; inset: 0; z-index: 50; background: var(--scrim); display: flex; align-items: flex-start; justify-content: center; padding-top: 14vh; }
  .pal { width: 620px; border: 1px solid var(--line2); border-radius: 16px; background: var(--panel); box-shadow: 0 40px 100px -20px #000; overflow: hidden; }
  input { width: 100%; padding: 18px 20px; background: none; border: 0; border-bottom: 1px solid var(--line); outline: 0; font: 500 17px var(--display); }
  ul { list-style: none; padding: 6px; max-height: 380px; overflow: auto; }
  li { display: flex; align-items: center; gap: 12px; padding: 9px 14px; border-radius: 9px; cursor: pointer; }
  li.sel { background: var(--panel2); box-shadow: inset 3px 0 var(--amber); }
  li.dng { color: var(--red); }
  li.none { color: var(--faint); cursor: default; }
  small { margin-left: auto; display: flex; gap: 4px; }
</style>
