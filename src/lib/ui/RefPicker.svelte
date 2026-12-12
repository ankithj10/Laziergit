<script lang="ts">
  let { value = $bindable(''), options, placeholder = '', label, onpick }: {
    value?: string;
    options: string[];
    placeholder?: string;
    label: string;
    onpick?: () => void;
  } = $props();

  const listId = `rp-${Math.random().toString(36).slice(2)}`;
  let open = $state(false);
  let active = $state(0);
  let typed = $state(false);
  let box: HTMLElement | undefined = $state();

  // Show everything until the user types, then narrow by substring.
  const shown = $derived(
    typed && value.trim() ? options.filter((o) => o.toLowerCase().includes(value.trim().toLowerCase())) : options,
  );

  function pick(o: string) {
    value = o;
    open = false;
    typed = false;
    onpick?.();
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      if (!open) { open = true; return; }
      const n = shown.length;
      if (n) active = (active + (e.key === 'ArrowDown' ? 1 : n - 1)) % n;
    } else if (e.key === 'Enter' && open && shown[active] !== undefined) {
      e.preventDefault();
      pick(shown[active]);
    } else if (e.key === 'Escape' && open) {
      e.stopPropagation();
      open = false;
    }
  }

  function outside(e: MouseEvent) {
    if (open && box && !e.composedPath().includes(box)) open = false;
  }

  $effect(() => {
    if (!open) return;
    active = Math.max(0, shown.indexOf(value));
  });

  $effect(() => {
    if (!open) return;
    box?.querySelector('.opt.act')?.scrollIntoView({ block: 'nearest' });
  });
</script>

<svelte:window onclick={outside} />

<div class="rp" bind:this={box}>
  <input
    bind:value
    {placeholder}
    aria-label={label}
    role="combobox"
    aria-expanded={open}
    aria-controls={listId}
    aria-autocomplete="list"
    autocomplete="off"
    spellcheck="false"
    onfocus={() => { typed = false; open = true; }}
    oninput={() => { typed = true; open = true; active = 0; }}
    onkeydown={keydown}
  />
  <button type="button" class="chev" tabindex="-1" aria-label="Show refs" onclick={() => (open = !open)}>▾</button>
  {#if open && shown.length}
    <div class="menu" role="listbox" id={listId}>
      {#each shown as o, i (o)}
        <button
          type="button"
          class="opt mono"
          class:act={i === active}
          class:cur={o === value}
          role="option"
          aria-selected={o === value}
          onmousemove={() => (active = i)}
          onclick={() => pick(o)}
        >{o}</button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .rp { position: relative; flex: 1; display: flex; min-width: 0; }
  input { flex: 1; min-width: 0; background: var(--bg); border: 1px solid var(--line2); border-radius: 8px; padding: 7px 28px 7px 10px; outline: 0; font: 12px var(--mono); color: var(--ink); }
  input:focus { border-color: var(--amber); }
  .chev { position: absolute; right: 2px; top: 0; bottom: 0; width: 26px; color: var(--dim); font-size: 11px; }
  .chev:hover { color: var(--ink); }
  .menu { position: absolute; left: 0; right: 0; top: calc(100% + 4px); z-index: 70; max-height: 260px; overflow: auto; background: var(--panel); border: 1px solid var(--line2); border-radius: 10px; padding: 4px; box-shadow: 0 6px 18px rgba(0,0,0,.35); display: flex; flex-direction: column; }
  .opt { flex: none; text-align: left; padding: 6px 10px; line-height: 1.4; border-radius: 6px; color: var(--ink); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .opt.act { background: var(--panel2); }
  .opt.cur { color: var(--amber); }
</style>
