<script lang="ts">
  import { auth, isSecretPrompt } from '../stores/auth.svelte';

  const p = $derived(auth.current);
  let value = $state('');

  // A fresh prompt always starts empty, so a previous secret can never leak into the next one.
  $effect(() => {
    void p?.id;
    value = '';
  });

  function submit() {
    const v = value;
    value = '';
    void auth.answer(v);
  }

  function cancel() {
    value = '';
    void auth.answer(null);
  }

  function onkey(e: KeyboardEvent) {
    if (!p) return;
    if (e.key === 'Escape') cancel();
    if (e.key === 'Enter') submit();
  }

  function focus(node: HTMLInputElement) {
    node.focus();
  }
</script>

<svelte:window onkeydown={onkey} />

{#if p}
  <div class="scrim" role="presentation">
    <div class="dlg" role="dialog" aria-modal="true" aria-label="Authentication required">
      <h3>Authentication required</h3>
      <p>{p.prompt}</p>
      {#key p.id}
        <input
          use:focus
          bind:value
          type={isSecretPrompt(p.prompt) ? 'password' : 'text'}
          autocomplete="off"
          spellcheck="false"
          aria-label={p.prompt}
        />
      {/key}
      <p class="hint">Sent straight to git for this one operation. LazierGit never stores it.</p>
      <div class="acts">
        <button class="btn" onclick={cancel}>Cancel <kbd>Esc</kbd></button>
        <button class="btn pri" onclick={submit}>Continue <kbd>↵</kbd></button>
      </div>
    </div>
  </div>
{/if}

<style>
  .scrim { position: fixed; inset: 0; z-index: 90; background: rgba(0,0,0,.55); display: grid; place-items: center; }
  .dlg { width: 440px; background: var(--panel); border: 1px solid var(--line2); border-radius: 14px; padding: 22px; }
  h3 { font: 600 18px var(--display); letter-spacing: -.01em; margin-bottom: 8px; }
  p { color: var(--dim); margin-bottom: 14px; word-break: break-word; }
  .hint { font-size: 11px; color: var(--faint); margin: 8px 0 16px; }
  input { width: 100%; background: var(--bg); border: 1px solid var(--line2); border-radius: 8px; padding: 9px 11px; outline: 0; }
  input:focus { border-color: var(--amber); }
  .acts { display: flex; justify-content: flex-end; gap: 10px; }
  .btn kbd { color: inherit; background: none; border-color: rgba(128,128,128,.4); }
</style>
