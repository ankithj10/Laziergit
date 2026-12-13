<script lang="ts">
  import { t } from '../i18n';
  import { isValidRefName } from '../refname';
  import { repo } from '../stores/repo.svelte';
  import Dialog from './Dialog.svelte';

  let { onclose }: { onclose: () => void } = $props();

  let name = $state('');
  let url = $state('');
  let busy = $state(false);
  let urlField: HTMLInputElement | undefined = $state();

  const trimmed = $derived(name.trim());
  const error = $derived.by(() => {
    if (!trimmed) return '';
    if (repo.remotes.some((r) => r.name === trimmed)) return t('nr.err.exists', { name: trimmed });
    if (!isValidRefName(trimmed)) return t('nr.err.invalid');
    return '';
  });
  const ready = $derived(!!trimmed && !!url.trim() && !error && !busy);

  async function add() {
    if (!ready) return;
    busy = true;
    const ok = await repo.addRemote(trimmed, url.trim());
    busy = false;
    if (ok) onclose();
  }

  function onkey(e: KeyboardEvent) {
    if (e.key !== 'Enter') return;
    e.preventDefault();
    // Enter on the name moves on to the URL while that is still empty.
    if (!url.trim()) urlField?.focus();
    else void add();
  }

  function focus(node: HTMLElement) {
    node.focus();
  }
</script>

<Dialog title={t('nr.title')} icon="☁" {onclose}>
  {#snippet field()}
    <input use:focus bind:value={name} onkeydown={onkey} placeholder={t('nr.ph')} aria-label={t('nr.aria')} spellcheck="false" autocomplete="off" />
  {/snippet}
  {#if error}<div class="err" role="alert">{error}</div>{/if}
  <div>
    <div class="lbl">{t('nr.url')}</div>
    <input class="url" bind:this={urlField} bind:value={url} onkeydown={onkey} placeholder={t('nr.url.ph')} aria-label={t('nr.url.aria')} spellcheck="false" autocomplete="off" />
  </div>
  {#snippet hints()}
    <span><kbd>↵</kbd> {t('nr.add')}</span>
    <span><kbd>esc</kbd> {t('dlg.cancel')}</span>
  {/snippet}
</Dialog>

<style>
  .url { width: 100%; height: 30px; background: var(--bg); border: 1px solid var(--line2); border-radius: 6px; padding: 0 9px; outline: 0; font: 12px var(--mono); }
  .url:focus { border-color: var(--amber-line); box-shadow: 0 0 0 3px var(--amber-soft); }
</style>
