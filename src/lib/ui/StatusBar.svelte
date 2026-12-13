<script lang="ts">
  import { brand } from '../brand';
  import { ipc, type RepoMeta } from '../ipc';
  import { formatKey } from '../keymap/bindings';
  import { focusCtx, hintsFor, keymap } from '../keymap/actions.svelte';
  import { settings } from '../settings/settings.svelte';
  import { repo } from '../stores/repo.svelte';
  import { shell } from '../stores/shell.svelte';
  import Icon from './Icon.svelte';

  // Hints come from the actions registered for the focused panel, so they always match what the keys do.
  const GENERAL: [string, string][] = [['2', 'files'], ['3', 'branches'], ['4', 'commits'], ['/', 'filter'], ['?', 'palette']];
  const hints = $derived.by((): [string, string][] => {
    // Re-evaluate when bindings change or a panel's selection changes which actions are enabled.
    void keymap.overrides;
    void repo.statusRev;
    void repo.historyBranch;
    const own = focusCtx.ctx ? hintsFor(focusCtx.ctx).map((h): [string, string] => [formatKey(h.key), h.label]) : [];
    return own.length ? [...own, ['?', 'palette']] : repo.root ? GENERAL : [['Ctrl K', 'palette'], ['Ctrl O', 'open']];
  });

  let meta = $state<RepoMeta | null>(null);

  // Reload when another repository opens.
  $effect(() => {
    const root = repo.root;
    if (!root) {
      meta = null;
      return;
    }
    ipc.repoMeta(root).then(
      (m) => { if (root === repo.root) meta = m; },
      () => { if (root === repo.root) meta = null; },
    );
  });

</script>

<footer class="status">
  <div class="hints">
    {#each hints as [k, label]}<span><kbd>{k}</kbd>{label}</span>{/each}
  </div>
  <span class="sp"></span>
  {#if repo.syncing}
    <span class="prog" role="status" title={repo.progress ?? ''}>{repo.syncing}: {repo.progress ?? 'starting…'}</span>
    <button class="cancel" onclick={() => repo.cancelSync()}>Cancel <kbd>Ctrl .</kbd></button>
  {:else if repo.busy}<span>working…</span>{/if}
  {#if repo.error}<span class="err" title={repo.error}>{repo.error}</span>{/if}
  {#if meta}
    {#if repo.autoFetchError}
      <span class="live" title={`The last background fetch failed: ${repo.autoFetchError}`}><i class="fail"></i>auto-fetch failed</span>
    {/if}
    <span>git <b>{meta.git_version}</b></span>
  {/if}
  <span>{brand.name} <b>{__APP_VERSION__}</b></span>
  {#if repo.root}
    <button class="sb" class:on={shell.open} aria-pressed={shell.open} onclick={() => shell.toggle()}>
      <Icon name="terminal" size={13} /><span class="lbl">Prompt</span> <kbd>Ctrl `</kbd>
    </button>
  {/if}
  <button class="sb" class:on={settings.data.showCommandLog} aria-pressed={settings.data.showCommandLog} onclick={() => settings.update({ showCommandLog: !settings.data.showCommandLog })}>
    <Icon name="terminal" size={13} /><span class="lbl">Command log</span> <kbd>Ctrl J</kbd>
  </button>
</footer>

<style>
  .status { display: flex; align-items: center; gap: 16px; padding: 0 6px 0 14px; border-top: 1px solid var(--line); background: var(--bg2); color: var(--faint); font: 400 10.5px var(--mono); min-width: 0; white-space: nowrap; overflow: hidden; }
  .hints { display: flex; gap: 12px; overflow: hidden; min-width: 0; }
  .hints span { display: flex; align-items: center; gap: 5px; }
  .status kbd { padding: 2px 4px; font-size: 9px; }
  .status b { color: var(--dim); font-weight: 500; }
  .sp { flex: 1; }
  .live { display: flex; align-items: center; gap: 6px; }
  .live i { width: 6px; height: 6px; border-radius: 50%; background: var(--green); box-shadow: 0 0 6px var(--green); }
  .live i.fail { background: var(--amber); box-shadow: 0 0 6px var(--amber); }
  .sb { display: flex; align-items: center; gap: 6px; height: 22px; padding: 0 8px; border-radius: 5px; color: inherit; font: inherit; }
  .sb:hover, .sb.on { background: var(--hover); color: var(--ink); }
  .prog { color: var(--amber); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 50%; }
  .cancel { color: var(--dim); padding: 2px 8px; border: 1px solid var(--line2); border-radius: 6px; font: inherit; }
  .cancel:hover { color: var(--red); border-color: var(--red); }
  .err { color: var(--red); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 60%; }
  @container app (max-width: 1000px) { .sb .lbl { display: none; } }
</style>
