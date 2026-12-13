<script lang="ts">
  import { t } from '../i18n';
  import type { StashScope } from '../ipc';
  import { repo } from '../stores/repo.svelte';
  import Dialog from './Dialog.svelte';

  let { onclose }: { onclose: () => void } = $props();

  let message = $state('');
  let scope = $state<StashScope>('all');
  let busy = $state(false);
  let field_: HTMLInputElement | undefined = $state();

  const SCOPES = [
    ['all', 'sb.stash.scope.all'],
    ['tracked', 'sb.stash.scope.tracked'],
    ['staged', 'sb.stash.scope.staged'],
    ['keep-index', 'sb.stash.scope.keepIndex'],
  ] as const;

  async function stash() {
    if (busy) return;
    busy = true;
    await repo.stashScoped(message.trim(), scope);
    busy = false;
    if (!repo.error) onclose();
  }

  function choose(s: StashScope) {
    scope = s;
    field_?.focus(); // so Enter still stashes
  }

  function onkey(e: KeyboardEvent) {
    if (e.key !== 'Enter') return;
    e.preventDefault();
    void stash();
  }

  function focus(node: HTMLElement) {
    node.focus();
  }
</script>

<Dialog title={t('ns.title')} icon="≡" {onclose}>
  {#snippet field()}
    <input bind:this={field_} use:focus bind:value={message} onkeydown={onkey} placeholder={t('ns.ph')} aria-label={t('ns.aria')} autocomplete="off" />
  {/snippet}
  <div>
    <div class="lbl">{t('ns.scope')}</div>
    <div class="chips" role="group" aria-label={t('ns.scope')}>
      {#each SCOPES as [id, label] (id)}
        <button type="button" class="chip" class:on={scope === id} aria-pressed={scope === id} onclick={() => choose(id)}>{t(label)}</button>
      {/each}
    </div>
  </div>
  {#snippet hints()}
    <span><kbd>↵</kbd> {t('ns.stash')}</span>
    <span><kbd>esc</kbd> {t('dlg.cancel')}</span>
  {/snippet}
</Dialog>
