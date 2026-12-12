<script lang="ts">
  import { t } from '../i18n';
  import { repo } from '../stores/repo.svelte';

  let { onclose }: { onclose: () => void } = $props();

  let name = $state('');
  let busy = $state(false);
  let field: HTMLInputElement;

  const local = $derived(repo.branches.filter((b) => !b.remote));
  const head = $derived(repo.status?.branch.head ?? null);

  /** Folder prefixes already used in this repo, most common first, so the chips follow the team's conventions. */
  const prefixes = $derived.by(() => {
    const n = new Map<string, number>();
    for (const b of local) {
      const i = b.name.lastIndexOf('/');
      if (i > 0) n.set(b.name.slice(0, i + 1), (n.get(b.name.slice(0, i + 1)) ?? 0) + 1);
    }
    const found = [...n.entries()].sort((a, b) => b[1] - a[1]).map(([p]) => p).slice(0, 5);
    return found.length ? found : ['feature/', 'fix/'];
  });

  const trimmed = $derived(name.trim());
  const error = $derived.by(() => {
    if (!trimmed) return '';
    if (local.some((b) => b.name === trimmed)) return t('nb.err.exists', { name: trimmed });
    if (/[\s~^:?*[\\\x00-\x1f\x7f]|\.\.|@\{|\/\/|^[-/]|[/.]$|\.lock$|^@$|\/\./.test(trimmed)) return t('nb.err.invalid');
    return '';
  });
  const ready = $derived(!!trimmed && !error && !busy);

  function togglePrefix(p: string) {
    const cur = prefixes.find((x) => name.startsWith(x));
    const rest = cur ? name.slice(cur.length) : name;
    name = cur === p ? rest : p + rest;
    field.focus();
    field.setSelectionRange(name.length, name.length);
  }

  async function create(checkout: boolean) {
    if (!ready) return;
    busy = true;
    await repo.createBranch(trimmed, null, checkout);
    busy = false;
    if (!repo.error) onclose();
  }

  function onkey(e: KeyboardEvent) {
    if (e.key === 'Escape') onclose();
    else if (e.key === 'Enter') {
      e.preventDefault();
      void create(!e.shiftKey);
    }
  }

  function focus(node: HTMLElement) {
    node.focus();
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="ov" onclick={onclose}>
  <div class="dlg" role="dialog" aria-label={t('nb.title')} tabindex="-1" onclick={(e) => e.stopPropagation()}>
    <div class="top">
      <span class="ic">⎇</span>
      <input bind:this={field} use:focus bind:value={name} onkeydown={onkey} placeholder={t('nb.ph')} aria-label={t('nb.aria')} spellcheck="false" autocomplete="off" />
    </div>
    <div class="body">
      {#if error}<div class="err" role="alert">{error}</div>{/if}
      <div>
        <div class="lbl">{t('nb.prefix')}</div>
        <div class="chips">
          {#each prefixes as p}
            <button type="button" class="chip" class:on={name.startsWith(p)} onclick={() => togglePrefix(p)}>{p}</button>
          {/each}
        </div>
      </div>
      <div class="base">
        <span class="lbl">{t('nb.base')}</span>
        <span class="chip on">{head ?? 'HEAD'}</span>
      </div>
    </div>
    <div class="foot">
      <span><kbd>↵</kbd> {t('nb.create')}</span>
      <span><kbd>⇧↵</kbd> {t('nb.createOnly')}</span>
      <span><kbd>esc</kbd> {t('nb.cancel')}</span>
    </div>
  </div>
</div>

<style>
  .ov { position: fixed; inset: 0; z-index: 50; background: var(--scrim); display: flex; align-items: flex-start; justify-content: center; padding-top: 14vh; }
  .dlg { width: 520px; max-width: calc(100vw - 32px); border: 1px solid var(--line2); border-radius: 16px; background: var(--panel); box-shadow: 0 40px 100px -20px #000; overflow: hidden; }
  .top { display: flex; align-items: center; gap: 10px; padding: 0 20px; border-bottom: 1px solid var(--line); }
  .ic { color: var(--amber); font-family: var(--mono); font-size: 16px; }
  input { flex: 1; min-width: 0; padding: 18px 0; background: none; border: 0; outline: 0; font: 500 17px var(--display); }
  .body { padding: 12px 20px 14px; display: grid; gap: 12px; }
  .lbl { font-size: 10.5px; color: var(--faint); text-transform: uppercase; letter-spacing: 0.07em; margin-bottom: 5px; }
  .chips { display: flex; gap: 6px; flex-wrap: wrap; }
  .chip { font: 11.5px var(--mono); background: var(--panel2); border: 1px solid var(--line2); color: var(--dim); border-radius: 6px; padding: 3px 9px; cursor: pointer; }
  .chip:hover { border-color: var(--line3); color: var(--ink); }
  .chip.on { color: var(--amber); border-color: var(--amber-line); background: var(--amber-soft); }
  .base { display: flex; align-items: center; gap: 10px; }
  .base .lbl { margin: 0; }
  .base .chip { cursor: default; }
  .err { color: var(--red); font-size: 12px; }
  .foot { display: flex; gap: 14px; padding: 9px 20px; border-top: 1px solid var(--line); background: var(--bg2); font-size: 11px; color: var(--faint); }
  .foot kbd { margin-right: 3px; }
</style>
