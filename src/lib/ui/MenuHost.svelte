<script lang="ts">
  import { tick } from 'svelte';
  import { menu, type MenuItem } from '../stores/menu.svelte';
  import Icon from './Icon.svelte';

  let box: HTMLElement | undefined = $state();
  let query = $state('');
  let pos = $state({ x: -9999, y: -9999 });

  const req = $derived(menu.current);
  type Action = Extract<MenuItem, { run: () => unknown }>;
  const isAction = (i: MenuItem): i is Action => 'run' in i;
  /** With a filter field, headers and separators drop out once the user types. */
  /** Long filterable lists (hundreds of remote branches) render this many matches; typing narrows the rest. */
  const LIMIT = 100;
  const matches = $derived.by(() => {
    const all = req?.items ?? [];
    const q = query.trim().toLowerCase();
    return q ? all.filter((i) => isAction(i) && i.label.toLowerCase().includes(q)) : all;
  });
  const truncated = $derived(req?.filter !== undefined && matches.length > LIMIT);
  const items = $derived(truncated ? matches.slice(0, LIMIT) : matches);
  /** Identity keys, so filtering reuses the rows that stay instead of re-rendering every one. */
  const keyed = $derived.by(() => {
    const seen = new Map<string, number>();
    return items.map((i) => {
      const base = 'separator' in i ? '-' : 'header' in i ? `h:${i.header}` : `a:${i.label}`;
      const n = seen.get(base) ?? 0;
      seen.set(base, n + 1);
      return { i, key: `${base}#${n}` };
    });
  });

  let placed = $state(false);
  $effect(() => {
    if (!req) return;
    query = '';
    placed = false;
    void place(req.at);
  });

  async function place(at: HTMLElement | { x: number; y: number }) {
    await tick();
    if (!box) return;
    const w = box.offsetWidth;
    const h = box.offsetHeight;
    const r = at instanceof HTMLElement ? at.getBoundingClientRect() : { left: at.x, right: at.x, top: at.y, bottom: at.y };
    let x = r.left;
    let y = r.bottom + (at instanceof HTMLElement ? 6 : 0);
    if (x + w > innerWidth - 8) x = Math.max(8, r.right - w);
    if (y + h > innerHeight - 8) y = Math.max(8, r.top - h - (at instanceof HTMLElement ? 6 : 0));
    pos = { x, y };
    placed = true;
    await tick(); // focus needs the menu visible
    (box.querySelector<HTMLElement>('input') ?? box.querySelector<HTMLElement>('[role=menuitem]:not([disabled])'))?.focus();
  }

  function run(i: Action) {
    menu.close();
    void i.run();
  }

  function onKey(e: KeyboardEvent) {
    if (!box) return;
    const rows = [...box.querySelectorAll<HTMLElement>('[role=menuitem]:not([disabled])')];
    const at = rows.indexOf(document.activeElement as HTMLElement);
    if (e.key === 'Escape') {
      e.preventDefault();
      menu.close();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const step = e.key === 'ArrowDown' ? 1 : -1;
      rows[(at + step + rows.length) % rows.length]?.focus();
    } else if (e.key === 'Enter' && document.activeElement?.tagName === 'INPUT') {
      e.preventDefault();
      rows[0]?.click();
    }
  }

  function outside(e: MouseEvent) {
    const path = e.composedPath();
    // A press on the anchor is left to its own click handler, which toggles.
    if (req && box && !path.includes(box) && !(req.at instanceof HTMLElement && path.includes(req.at))) menu.close();
  }
</script>

<svelte:window onmousedown={outside} onresize={() => menu.close()} />

{#if req}
  <div class="menu" class:wide={req.filter !== undefined} class:grow={req.grow} class:placed role="menu" tabindex="-1" bind:this={box} style:left="{pos.x}px" style:top="{pos.y}px" style:width={req.width ? `${req.width}px` : undefined} onkeydown={onKey}>
    {#if req.title}<div class="title" title={req.title}>{req.title}</div>{/if}
    {#if req.filter !== undefined}
      <label class="field find"><Icon name="search" size={14} /><input bind:value={query} placeholder={req.filter} aria-label={req.filter} /></label>
    {/if}
    {#each keyed as { i, key } (key)}
      {#if 'separator' in i}
        <div class="sep" role="separator"></div>
      {:else if 'header' in i}
        <div class="hdr">{i.header}</div>
      {:else}
        <button role="menuitem" class:danger={i.danger} disabled={i.disabled} title={i.title ?? i.label} onclick={() => run(i)}>
          {#if i.icon}<Icon name={i.icon} />{:else}<span class="noic"></span>{/if}
          <span class="lbl">{i.label}</span>
          {#if i.kbd}<kbd>{i.kbd}</kbd>{/if}
        </button>
      {/if}
    {:else}
      <div class="hdr none">No matches</div>
    {/each}
    {#if truncated}<div class="hdr none">Showing first {LIMIT} of {matches.length} — type to narrow</div>{/if}
  </div>
{/if}

<style>
  .menu { position: fixed; z-index: 120; min-width: 240px; max-width: 340px; max-height: min(420px, calc(100vh - 16px)); overflow: auto; padding: 5px; border-radius: 11px; background: var(--panel); border: 1px solid var(--line2); box-shadow: 0 6px 18px rgba(0, 0, 0, .35); outline: 0; visibility: hidden; contain: layout paint; }
  /* Hidden until measured and positioned, so it never flashes at the wrong place. */
  .menu.placed { visibility: visible; animation: pop .1s ease-out; }
  .menu.wide { width: 600px; max-width: calc(100vw - 16px); }
  .menu.grow { width: max-content; min-width: 340px; max-width: min(640px, calc(100vw - 16px)); }
  @keyframes pop { from { opacity: 0; } }
  .title { padding: 8px 10px 6px; font: 600 13px var(--display); color: var(--ink); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  /* Stays pinned while a long list scrolls underneath. */
  .find { margin: 3px 3px 6px; position: sticky; top: 0; z-index: 1; background: var(--panel); }
  .hdr { padding: 8px 10px 5px; font: 600 9.5px var(--mono); letter-spacing: .12em; text-transform: uppercase; color: var(--faint); }
  .hdr.none { text-transform: none; letter-spacing: 0; font: 12px var(--ui); }
  .sep { height: 1px; background: var(--line2); margin: 5px 4px; }
  button { display: flex; align-items: center; gap: 10px; width: 100%; height: 30px; padding: 0 8px 0 10px; border-radius: 6px; color: var(--ink); text-align: left; font-size: 12.5px; }
  button :global(.ic) { color: var(--faint); }
  .noic { width: 15px; flex: none; }
  .lbl { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  kbd { border-color: transparent; background: transparent; }
  button:hover:not(:disabled), button:focus-visible { background: var(--amber-soft); outline: 0; }
  button:hover:not(:disabled) :global(.ic), button:focus-visible :global(.ic) { color: var(--amber); }
  button.danger, button.danger :global(.ic) { color: var(--red); }
  button.danger:hover:not(:disabled), button.danger:focus-visible { background: color-mix(in srgb, var(--red) 12%, transparent); }
  button.danger:hover :global(.ic) { color: var(--red); }
  button:disabled { opacity: .38; cursor: default; }
</style>
