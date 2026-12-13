<script lang="ts">
  import { t } from '../i18n';
  import { isValidRefName } from '../refname';
  import { repo } from '../stores/repo.svelte';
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
    return found.length ? found : ['feature/', 'fix/'];
  });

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
      {#each prefixes as p}
        <button type="button" class="chip" class:on={name.startsWith(p)} onclick={() => togglePrefix(p)}>{p}</button>
      {/each}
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
