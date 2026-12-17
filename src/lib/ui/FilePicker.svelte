<script lang="ts">
  import { tick } from 'svelte';
  import { t } from '../i18n';
  import type { CommitFile } from '../ipc';
  import Icon from './Icon.svelte';

  /** One-line stand-in for a file list: previous / next around a button that opens the list. */
  let { files, path, onpick }: { files: CommitFile[]; path: string | null; onpick: (path: string) => void } = $props();

  let open = $state(false);
  let query = $state('');
  let pos = $state({ x: 0, y: 0, w: 440, h: 360 });
  let box: HTMLElement | undefined = $state();
  let trigger: HTMLButtonElement | undefined = $state();
  let pop: HTMLElement | undefined = $state();

  const index = $derived(files.findIndex((f) => f.path === path));
  const current = $derived(files[index]);
  const matches = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return q ? files.filter((f) => f.path.toLowerCase().includes(q)) : files;
  });
  const name = (p: string) => p.slice(p.lastIndexOf('/') + 1);
  const dir = (p: string) => p.slice(0, Math.max(0, p.lastIndexOf('/')));

  async function show() {
    if (!trigger) return;
    const r = trigger.getBoundingClientRect();
    const w = Math.min(Math.max(r.width, 440), innerWidth - 16);
    const y = r.bottom + 4;
    pos = { x: Math.max(8, Math.min(r.left, innerWidth - w - 8)), y, w, h: Math.max(160, Math.min(420, innerHeight - y - 8)) };
    query = '';
    open = true;
    await tick();
    pop?.querySelector('input')?.focus();
    pop?.querySelector('.sel')?.scrollIntoView({ block: 'nearest' });
  }

  async function close() {
    open = false;
    await tick();
    trigger?.focus();
  }

  function pick(p: string) {
    onpick(p);
    void close();
  }

  const step = (d: number) => {
    const next = files[index + d];
    if (next) onpick(next.path);
  };

  function onKey(e: KeyboardEvent) {
    if (!open || !pop) return;
    const rows = [...pop.querySelectorAll<HTMLElement>('[role=option]')];
    const at = rows.indexOf(document.activeElement as HTMLElement);
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      void close();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      e.stopPropagation();
      rows[Math.max(0, Math.min(rows.length - 1, at + (e.key === 'ArrowDown' ? 1 : -1)))]?.focus();
    } else if (e.key === 'Enter' && document.activeElement?.tagName === 'INPUT' && matches[0]) {
      e.preventDefault();
      pick(matches[0].path);
    }
  }

  function outside(e: MouseEvent) {
    if (open && box && !e.composedPath().includes(box)) open = false;
  }
</script>

<svelte:window onmousedown={outside} onresize={() => (open = false)} />

<!-- The keyboard actions for a commit's files find the current one as `.ff.sel` inside this context. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="picker" data-ctx="commitfiles" bind:this={box} onkeydown={onKey}>
  <button class="ib xs prev" disabled={index <= 0} aria-label={t('picker.prev')} title={t('picker.prev')} onclick={() => step(-1)}><Icon name="chev" size={14} /></button>
  <button class="trigger" class:ff={!open} class:sel={!open} bind:this={trigger} title={path} aria-haspopup="listbox" aria-expanded={open} onclick={() => (open ? close() : show())}>
    {#if current}<span class="st {current.status}">{current.status}</span><span class="nm">{name(current.path)}<small>{dir(current.path)}</small></span>{/if}
    <span class="count">{index + 1}/{files.length}</span><Icon name="chev" size={12} />
  </button>
  <button class="ib xs next" disabled={index < 0 || index >= files.length - 1} aria-label={t('picker.next')} title={t('picker.next')} onclick={() => step(1)}><Icon name="chev" size={14} /></button>
  {#if open}
    <div class="pop" data-picker-pop bind:this={pop} style:left="{pos.x}px" style:top="{pos.y}px" style:width="{pos.w}px" style:max-height="{pos.h}px">
      <label class="field find"><Icon name="search" size={14} /><input bind:value={query} placeholder={t('picker.filter', { count: files.length })} aria-label={t('picker.label')} /></label>
      <div role="listbox" aria-label={t('picker.label')}>
        {#each matches as f (f.path)}
          <button class="ff row" class:sel={f.path === path} role="option" aria-selected={f.path === path} title={f.path} onclick={() => pick(f.path)}>
            <span class="st {f.status}">{f.status}</span><span class="nm">{name(f.path)}<small>{dir(f.path)}</small></span>
            {#if f.additions !== null}<span class="add">+{f.additions}</span>{/if}
            {#if f.deletions !== null}<span class="del">−{f.deletions}</span>{/if}
          </button>
        {:else}
          <div class="none">{t('picker.none')}</div>
        {/each}
      </div>
    </div>
  {/if}
</div>

<style>
  .picker { flex: 1 1 220px; min-width: 0; display: flex; align-items: center; gap: 4px; }
  .prev :global(.ic) { transform: rotate(90deg); }
  .next :global(.ic) { transform: rotate(-90deg); }
  .picker > .ib:disabled { opacity: .35; cursor: default; }
  .trigger { flex: 1; min-width: 0; height: 30px; display: flex; align-items: center; gap: 8px; padding: 0 9px; border: 1px solid var(--line2); border-radius: 7px; background: var(--panel2); color: var(--ink); text-align: left; font-size: 12.5px; }
  .trigger:hover, .trigger[aria-expanded='true'] { border-color: var(--amber-line); }
  .nm { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  small { margin-left: 8px; color: var(--faint); font-size: 11px; }
  .count { font: 500 10px var(--mono); color: var(--dim); }
  .pop { position: fixed; z-index: 100; overflow: auto; padding: 0 5px 5px; border-radius: 11px; background: var(--panel); border: 1px solid var(--line3); box-shadow: var(--shadow); }
  .find { margin: 0 0 4px; position: sticky; top: 0; z-index: 1; background: var(--panel); padding-block: 5px; box-sizing: content-box; }
  .row { display: flex; align-items: center; gap: 8px; width: 100%; height: 30px; padding: 0 8px; border-radius: 6px; text-align: left; color: var(--dim); font-size: 12.5px; }
  .row:hover, .row:focus-visible { background: var(--hover); color: var(--ink); outline: 0; }
  .row.sel { background: var(--sel); color: var(--ink); }
  .st { font: 600 10px var(--mono); width: 12px; flex: none; }
  .st.M { color: var(--amber); } .st.A { color: var(--green); } .st.D { color: var(--red); }
  .add, .del { font: 500 10px var(--mono); flex: none; min-width: 30px; text-align: right; }
  .add { color: var(--green); } .del { color: var(--red); }
  .none { padding: 10px 8px; color: var(--faint); font-style: italic; }
</style>
