<script lang="ts">
  import { t } from '../i18n';
  import { isValidRefName } from '../refname';
  import { repo } from '../stores/repo.svelte';
  import Dialog from './Dialog.svelte';

  let { onclose }: { onclose: () => void } = $props();

  let name = $state('');
  let busy = $state(false);

  const head = $derived(repo.status?.branch.head ?? null);
  const trimmed = $derived(name.trim());
  const error = $derived.by(() => {
    if (!trimmed) return '';
    if (repo.tags.some((x) => x.name === trimmed)) return t('nt.err.exists', { name: trimmed });
    if (!isValidRefName(trimmed)) return t('nt.err.invalid');
    return '';
  });
  const ready = $derived(!!trimmed && !error && !busy);

  async function create() {
    if (!ready) return;
    busy = true;
    await repo.createTag(trimmed);
    busy = false;
    if (!repo.error) onclose();
  }

  function onkey(e: KeyboardEvent) {
    if (e.key !== 'Enter') return;
    e.preventDefault();
    void create();
  }

  function focus(node: HTMLElement) {
    node.focus();
  }
</script>

<Dialog title={t('nt.title')} icon="#" {onclose}>
  {#snippet field()}
    <input use:focus bind:value={name} onkeydown={onkey} placeholder={t('nt.ph')} aria-label={t('nt.aria')} spellcheck="false" autocomplete="off" />
  {/snippet}
  {#if error}<div class="err" role="alert">{error}</div>{/if}
  <div class="base">
    <span class="lbl">{t('nt.base')}</span>
    <span class="chip on">{head ?? 'HEAD'}</span>
  </div>
  {#snippet hints()}
    <span><kbd>↵</kbd> {t('nt.create')}</span>
    <span><kbd>esc</kbd> {t('dlg.cancel')}</span>
  {/snippet}
</Dialog>
