<script lang="ts">
  import { t } from '../i18n';
  import { integrations } from '../stores/integrations.svelte';

  const r = $derived(integrations.runner);
  const trusting = $derived(integrations.trusting);
  const prompt = $derived(r && r.phase === 'prompt' ? r.cmd.prompts[r.index] : null);

  let text = $state('');
  // Start each input prompt from its own initial value.
  $effect(() => {
    if (prompt?.kind === 'input') text = prompt.initial;
  });

  function onkey(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      if (trusting) integrations.trusting = null;
      else if (r && r.phase !== 'running') integrations.cancel();
    }
  }

  function submitText(e: Event) {
    e.preventDefault();
    integrations.answer(text);
  }

  const line = (argv: string[]) => argv.map((a) => (/[\s"]/.test(a) ? JSON.stringify(a) : a)).join(' ');
</script>

<svelte:window onkeydown={onkey} />

{#if trusting}
  <div class="scrim" role="presentation" onclick={() => (integrations.trusting = null)}>
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="dlg wide" role="alertdialog" aria-modal="true" aria-label={t('cmd.trustTitle')} tabindex="-1" onclick={(e) => e.stopPropagation()}>
      <h3>{t('cmd.trustTitle')}</h3>
      <p>{t('cmd.trustBody')}</p>
      <pre class="src mono">{trusting.source}</pre>
      <div class="acts">
        <button class="btn" onclick={() => (integrations.trusting = null)}>{t('cmd.cancel')} <kbd>Esc</kbd></button>
        <button class="btn pri" onclick={() => integrations.trust()}>{t('cmd.trust')}</button>
      </div>
    </div>
  </div>
{:else if r}
  <div class="scrim" role="presentation" onclick={() => r.phase !== 'running' && integrations.cancel()}>
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="dlg" role="dialog" aria-modal="true" aria-label={r.cmd.title} tabindex="-1" onclick={(e) => e.stopPropagation()}>
      <h3>{r.cmd.title}</h3>
      {#if prompt}
        <form onsubmit={submitText}>
          <p>{prompt.title}</p>
          {#if prompt.kind === 'input'}
            <!-- svelte-ignore a11y_autofocus -->
            <input class="in" bind:value={text} aria-label={prompt.title} autofocus />
            <div class="acts">
              <button type="button" class="btn" onclick={() => integrations.cancel()}>{t('cmd.cancel')}</button>
              <button type="submit" class="btn pri">{t('cmd.run')}</button>
            </div>
          {:else if prompt.kind === 'confirm'}
            <div class="acts">
              <button type="button" class="btn" onclick={() => integrations.cancel()}>{t('cmd.cancel')}</button>
              <button type="button" class="btn pri" onclick={() => integrations.answer('yes')}>OK</button>
            </div>
          {:else}
            <div class="opts" role="listbox" aria-label={prompt.title}>
              {#if prompt.from_command.length && !r?.options}<p role="status">…</p>{/if}
              {#each r?.options ?? prompt.options as o}
                <button type="button" role="option" aria-selected="false" class="opt" onclick={() => integrations.answer(o)}>{o}</button>
              {/each}
            </div>
            <div class="acts"><button type="button" class="btn" onclick={() => integrations.cancel()}>{t('cmd.cancel')}</button></div>
          {/if}
        </form>
      {:else if r.phase === 'confirm'}
        <p>{t('cmd.confirmTitle')}</p>
        <pre class="src mono">{line(r.argv)}</pre>
        <div class="acts">
          <button class="btn" onclick={() => integrations.cancel()}>{t('cmd.cancel')} <kbd>Esc</kbd></button>
          <button class="btn pri" onclick={() => integrations.run()}>{t('cmd.run')}</button>
        </div>
      {:else if r.phase === 'running'}
        <p role="status">…</p>
        <pre class="src mono">{line(r.argv)}</pre>
      {:else}
        {#if r.error}<p class="err" role="alert">{r.error}</p>{/if}
        {#if r.result}
          <pre class="src mono">{line(r.result.argv)}</pre>
          {#if r.result.code !== 0}<p class="err" role="status">{t('cmd.exit', { code: r.result.code })}</p>{/if}
          {#if r.result.stdout || r.result.stderr}
            <p class="lbl">{t('cmd.output')}</p>
            <pre class="out mono">{r.result.stdout}{r.result.stderr}</pre>
          {/if}
        {/if}
        <div class="acts"><button class="btn pri" onclick={() => integrations.cancel()}>{t('cmd.close')} <kbd>Esc</kbd></button></div>
      {/if}
    </div>
  </div>
{/if}

<style>
  .scrim { position: fixed; inset: 0; z-index: 85; background: var(--scrim); display: grid; place-items: center; }
  .dlg { width: 460px; max-width: 92vw; max-height: 86vh; overflow: auto; background: var(--panel); border: 1px solid var(--line2); border-radius: 14px; padding: 22px; }
  .dlg.wide { width: 640px; }
  h3 { font: 600 18px var(--display); letter-spacing: -.01em; margin-bottom: 8px; }
  p { color: var(--dim); margin-bottom: 12px; white-space: pre-wrap; }
  .lbl { margin: 8px 0 4px; font: 600 10px var(--mono); letter-spacing: .14em; text-transform: uppercase; color: var(--faint); }
  .err { color: var(--red); }
  .in { width: 100%; background: var(--bg); border: 1px solid var(--amber); border-radius: 8px; padding: 7px 10px; outline: 0; margin-bottom: 14px; }
  .src, .out { background: var(--bg); border: 1px solid var(--line); border-radius: 8px; padding: 10px; margin-bottom: 14px; white-space: pre-wrap; word-break: break-all; max-height: 40vh; overflow: auto; }
  .out { max-height: 32vh; }
  .opts { display: flex; flex-direction: column; gap: 4px; margin-bottom: 14px; }
  .opt { text-align: left; padding: 7px 10px; border: 1px solid var(--line2); border-radius: 8px; }
  .opt:hover { border-color: var(--amber); background: var(--panel2); }
  .acts { display: flex; justify-content: flex-end; gap: 10px; }
</style>
