<script lang="ts">
  import { t } from '../i18n';
  import { isValidRefName } from '../refname';
  import { repo } from '../stores/repo.svelte';
  import { branchPrefixes } from '../stores/branchPrefixes.svelte';
  import Dialog from './Dialog.svelte';

  let { onclose }: { onclose: () => void } = $props();

  let name = $state('');
  let busy = $state(false);
  let field_: HTMLInputElement | undefined = $state();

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
    const custom = branchPrefixes.list;
    const rest = found.filter((p) => !custom.includes(p));
    const all = [...custom, ...rest];
    return all.length ? all : ['feature/', 'fix/'];
  });

  let adding = $state(false);
  let newPrefix = $state('');

  function addPrefix() {
    if (branchPrefixes.add(newPrefix)) {
      newPrefix = '';
      adding = false;
      field_?.focus();
    }
  }

  function prefixKey(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === 'Enter') {
      e.preventDefault();
      addPrefix();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      adding = false;
      newPrefix = '';
      field_?.focus();
    }
  }

  const trimmed = $derived(name.trim());
  const error = $derived.by(() => {
    if (!trimmed) return '';
    if (local.some((b) => b.name === trimmed)) return t('nb.err.exists', { name: trimmed });
    if (!isValidRefName(trimmed)) return t('nb.err.invalid');
    return '';
  });
  const ready = $derived(!!trimmed && !error && !busy);

  function togglePrefix(p: string) {
    const cur = prefixes.find((x) => name.startsWith(x));
    const rest = cur ? name.slice(cur.length) : name;
    name = cur === p ? rest : p + rest;
    field_?.focus();
    field_?.setSelectionRange(name.length, name.length);
  }

  async function create(checkout: boolean) {
    if (!ready) return;
    busy = true;
    await repo.createBranch(trimmed, null, checkout);
    busy = false;
    if (!repo.error) onclose();
  }

  function onkey(e: KeyboardEvent) {
    if (e.key !== 'Enter') return;
    e.preventDefault();
    void create(!e.shiftKey);
  }

  function focus(node: HTMLElement) {
    node.focus();
  }
</script>

<Dialog title={t('nb.title')} icon="⎇" {onclose}>
  {#snippet field()}
    <input bind:this={field_} use:focus bind:value={name} onkeydown={onkey} placeholder={t('nb.ph')} aria-label={t('nb.aria')} spellcheck="false" autocomplete="off" />
  {/snippet}
  {#if error}<div class="err" role="alert">{error}</div>{/if}
  <div>
    <div class="lbl">{t('nb.prefix')}</div>
    <div class="chips">
      {#each prefixes as p (p)}
        <span class="pfx">
          <button type="button" class="chip" class:on={name.startsWith(p)} onclick={() => togglePrefix(p)}>{p}</button>{#if branchPrefixes.list.includes(p)}<button type="button" class="chip x" aria-label={t('nb.removePrefix', { name: p })} onclick={() => branchPrefixes.remove(p)}>×</button>{/if}
        </span>
      {/each}
      {#if adding}
        <input class="pin" use:focus bind:value={newPrefix} onkeydown={prefixKey} onblur={() => { if (!newPrefix.trim()) adding = false; }} placeholder={t('nb.prefixPh')} aria-label={t('nb.addPrefix')} spellcheck="false" autocomplete="off" />
      {:else}
        <button type="button" class="chip" title={t('nb.addPrefix')} aria-label={t('nb.addPrefix')} onclick={() => (adding = true)}>+</button>
      {/if}
    </div>
  </div>
  <div class="base">
    <span class="lbl">{t('nb.base')}</span>
    <span class="chip on">{head ?? 'HEAD'}</span>
  </div>
  {#snippet hints()}
    <span><kbd>↵</kbd> {t('nb.create')}</span>
    <span><kbd>⇧↵</kbd> {t('nb.createOnly')}</span>
    <span><kbd>esc</kbd> {t('dlg.cancel')}</span>
  {/snippet}
</Dialog>

<style>
    .pfx { display: inline-flex; }
  .pfx :global(.chip:first-child:not(:last-child)) { border-top-right-radius: 0; border-bottom-right-radius: 0; }
  .pfx :global(.chip.x) { border-left: 0; border-top-left-radius: 0; border-bottom-left-radius: 0; padding: 3px 6px; }
  .pin { width: 110px; font: 11.5px var(--mono); padding: 3px 8px; }
</style>
