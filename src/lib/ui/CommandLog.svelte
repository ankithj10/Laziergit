<script lang="ts">
  import { t } from '../i18n';
  import { repo } from '../stores/repo.svelte';
  import { shell } from '../stores/shell.svelte';
  const recent = $derived(repo.commands.slice(-60));
  let line = $state('');
  let out: HTMLElement | undefined = $state();
  let input: HTMLInputElement | undefined = $state();

  // Focus the prompt each time it is opened.
  $effect(() => {
    if (shell.focusRev && shell.open) input?.focus();
  });

  // Keep the newest output in view.
  $effect(() => {
    shell.entries.length;
    if (out) out.scrollTop = out.scrollHeight;
  });

  const MIN_H = 60;
  const KEY = 'commandLogHeight';
  let height = $state(100);
  try {
    const saved = Number(localStorage.getItem(KEY));
    if (saved >= MIN_H) height = saved;
  } catch {}

  const maxH = () => Math.max(MIN_H, Math.round(window.innerHeight * 0.7));

  function startDrag(e: PointerEvent) {
    e.preventDefault();
    const startY = e.clientY;
    const startH = height;
    const target = e.currentTarget as HTMLElement;
    target.setPointerCapture(e.pointerId);
    const move = (m: PointerEvent) => {
      height = Math.min(maxH(), Math.max(MIN_H, startH + (startY - m.clientY)));
    };
    const up = () => {
      target.removeEventListener('pointermove', move);
      target.removeEventListener('pointerup', up);
      target.removeEventListener('pointercancel', up);
      try { localStorage.setItem(KEY, String(height)); } catch {}
    };
    target.addEventListener('pointermove', move);
    target.addEventListener('pointerup', up);
    target.addEventListener('pointercancel', up);
  }

  function onHandleKey(e: KeyboardEvent) {
    if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
    e.preventDefault();
    height = Math.min(maxH(), Math.max(MIN_H, height + (e.key === 'ArrowUp' ? 20 : -20)));
    try { localStorage.setItem(KEY, String(height)); } catch {}
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      e.preventDefault();
      const l = line;
      line = '';
      void shell.run(l);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      if (shell.running) void shell.cancel();
      else if (line) line = '';
      else shell.toggle();
    } else if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      e.preventDefault();
      line = shell.step(e.key === 'ArrowUp' ? -1 : 1);
    }
  }
</script>

<section class="log" aria-label="Command log">
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class="grip"
    role="separator"
    aria-orientation="horizontal"
    aria-label="Resize command log"
    tabindex="0"
    onpointerdown={startDrag}
    onkeydown={onHandleKey}
  ></div>
  <div class="inner" style:height="{height}px">
    {#each recent as c}
      <div class:ok={c.exit_code === 0} class:bad={c.exit_code !== 0}>
        {c.argv.join(' ')} <span class="ms">{c.duration_ms}ms</span>
        {#if c.exit_code !== 0 && c.stderr}<em>{c.stderr}</em>{/if}
      </div>
    {:else}
      <div class="idle">git commands appear here</div>
    {/each}
  </div>
  {#if shell.open && shell.entries.length}
    <div class="out" bind:this={out}>
      <button class="x" title={t('log.clear')} aria-label={t('log.clear')} onclick={() => shell.clear()}>×</button>
      {#each shell.entries as e}
        <div class="cmd" class:bad={e.code !== 0}>{e.line}</div>
        {#if e.out}<pre>{e.out}</pre>{/if}
      {/each}
    </div>
  {/if}
  {#if repo.root && shell.open}
    <div class="prompt">
      <span class="ps">$</span>
      <input
        bind:this={input}
        bind:value={line}
        onkeydown={onKey}
        readonly={shell.running}
        placeholder={shell.running ? 'running… (Esc to cancel)' : t('log.prompt')}
        spellcheck="false"
        autocomplete="off"
        aria-label={t('log.prompt')}
      />
      {#if shell.running}<button class="stop" onclick={() => shell.cancel()}>{t('log.cancel')}</button>{/if}
    </div>
  {/if}
</section>

<style>
  .log { position: relative; border-top: 1px solid var(--line); background: var(--sign-bg); }
  .grip { position: absolute; left: 0; right: 0; top: -3px; height: 7px; z-index: 5; cursor: ns-resize; touch-action: none; }
  .grip:focus-visible { outline: 0; }
  .inner { padding: 8px 16px; overflow: auto; font: 11px/1.7 var(--mono); color: var(--dim); display: flex; flex-direction: column-reverse; }
  .inner > div::before { content: "$ "; color: var(--amber); }
  .ok::after { content: " ✓"; color: var(--green); }
  .bad::after { content: " ✗"; color: var(--red); }
  .idle::before { content: ""; }
  .ms { color: var(--faint); }
  em { color: var(--red); font-style: normal; margin-left: 8px; }
  .out { position: relative; max-height: 140px; overflow: auto; padding: 6px 16px; border-top: 1px solid var(--line); font: 11px/1.6 var(--mono); color: var(--dim); }
  .out .cmd::before { content: "$ "; color: var(--amber); }
  .out .cmd.bad::after { content: " ✗"; color: var(--red); }
  .out pre { margin: 0; font: inherit; white-space: pre-wrap; word-break: break-all; }
  .x { position: sticky; top: 0; float: right; background: none; border: 0; color: var(--faint); cursor: pointer; font-size: 14px; line-height: 1; }
  .prompt { display: flex; align-items: center; gap: 8px; padding: 4px 16px; border-top: 1px solid var(--line); font: 11px/1.7 var(--mono); }
  .ps { color: var(--amber); }
  input { flex: 1; min-width: 0; background: none; border: 0; outline: 0; color: inherit; font: inherit; }
  input::placeholder { color: var(--faint); }
  .stop { background: none; border: 1px solid var(--line); color: var(--dim); border-radius: 4px; font: inherit; cursor: pointer; padding: 0 6px; }
</style>
