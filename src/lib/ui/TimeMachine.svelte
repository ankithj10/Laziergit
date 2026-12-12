<script lang="ts">
  import { errorMessage, ipc, type ReflogEntry } from '../ipc';
  import { fuzzyFilter } from '../filter';
  import { confirmDialog } from '../stores/confirm.svelte';
  import { t } from '../i18n';
  import { repo } from '../stores/repo.svelte';
  import Icon from './Icon.svelte';
  import type { IconName } from './icons';

  let entries = $state<ReflogEntry[]>([]);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let branchFrom = $state<{ oid: string; name: string } | null>(null);
  let seq = 0;
  let filter = $state('');
  const shown = $derived(fuzzyFilter(entries, filter, (e) => `${e.oid.slice(0, 7)} ${e.message}`));

  // Reload whenever the repository or its history changes (every undo/redo/commit bumps these).
  $effect(() => {
    void repo.historyRev;
    void repo.statusRev;
    const root = repo.root;
    if (!root) return;
    const mine = ++seq;
    loading = true;
    ipc.reflog(root, 500).then(
      (e) => {
        if (mine !== seq) return;
        entries = e;
        error = null;
        loading = false;
      },
      (e) => {
        if (mine !== seq) return;
        // An unborn branch has no reflog yet.
        entries = [];
        loading = false;
        error = /ambiguous argument|unknown revision|bad default revision/i.test(errorMessage(e)) ? null : errorMessage(e);
      },
    );
  });

  async function createBranch() {
    if (!branchFrom) return;
    const { oid, name } = branchFrom;
    if (!name.trim()) return;
    branchFrom = null;
    await repo.createBranchAt(name.trim(), oid);
    repo.timeOpen = false;
  }

  async function hardReset(e: ReflogEntry) {
    const ok = await confirmDialog.ask(
      t('cf.reflogReset.title'),
      t('cf.reflogReset.body', { oid: e.oid.slice(0, 7) }),
      { confirmLabel: t('cf.hardReset'), danger: true },
    );
    if (ok) {
      await repo.reset(e.oid, 'hard');
      repo.timeOpen = false;
    }
  }

  const OP_ICON: Record<string, IconName> = {
    commit: 'commit', checkout: 'checkout', pull: 'pull', merge: 'merge', reset: 'undo', 'cherry-pick': 'cherry', rebase: 'rebase',
    revert: 'revert', reword: 'pencil', amend: 'amend', clone: 'cloud', branch: 'branch', undo: 'undo', redo: 'redo', fetch: 'refresh', stash: 'stash',
  };
  /** "rebase (finish): returning to refs/heads/x" -> op "rebase", rest "(finish): returning to ..." split at the colon. */
  function parse(e: ReflogEntry): { op: string; icon: IconName; text: string } {
    const m = e.message.match(/^([^:]+?)(?: \(([^)]*)\))?:\s*(.*)$/s);
    const op = e.kind !== 'action' ? e.kind : m ? m[1].trim().toLowerCase() : 'update';
    const text = m ? (m[2] ? `${m[2]}: ${m[3]}` : m[3]) : e.message;
    return { op, icon: OP_ICON[op] ?? OP_ICON[op.split(' ')[0]] ?? 'history', text };
  }

  function dayLabel(epoch: number): string {
    const d = new Date(epoch * 1000);
    const midnight = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
    const days = Math.round((midnight(new Date()) - midnight(d)) / 86400000);
    if (days <= 0) return 'Today';
    if (days === 1) return 'Yesterday';
    return d.toLocaleDateString(undefined, { weekday: 'long', month: 'short', day: 'numeric', year: days > 300 ? 'numeric' : undefined });
  }
  const groups = $derived.by(() => {
    const out: { day: string; rows: ReflogEntry[] }[] = [];
    for (const e of shown) {
      const day = dayLabel(e.time);
      const last = out[out.length - 1];
      if (last?.day === day) last.rows.push(e);
      else out.push({ day, rows: [e] });
    }
    return out;
  });

  function onWindowKey(ev: KeyboardEvent) {
    if (ev.key === 'Escape') {
      ev.stopPropagation();
      repo.timeOpen = false;
    }
  }

  function onBranchKey(ev: KeyboardEvent) {
    if (ev.key === 'Enter') void createBranch();
    if (ev.key === 'Escape') branchFrom = null;
  }
</script>

<svelte:window onkeydown={onWindowKey} />
<div class="scrim" role="presentation" onclick={() => (repo.timeOpen = false)}></div>
<div class="tm" role="dialog" aria-label="Time machine">
  <div class="tmh">
    <b>Time machine</b><span class="vsub">every move HEAD made, newest first</span>
    <button class="ib xs close" aria-label="Close" onclick={() => (repo.timeOpen = false)}><Icon name="x" size={13} /></button>
  </div>
  <label class="field filter"><Icon name="filter" size={14} /><!-- svelte-ignore a11y_autofocus --><input data-filter autofocus bind:value={filter} onkeydown={(e) => { if (e.key === 'Escape' && filter) { e.stopPropagation(); filter = ''; } }} placeholder="Filter: commit, checkout, rebase…" aria-label="Filter reflog" /></label>
  <div class="plain" role="list" aria-label="Reflog">
    {#each groups as grp (grp.day)}
      <div class="rday">{grp.day}</div>
      {#each grp.rows as e (e.index)}
        {@const p = parse(e)}
        <div class="rl" class:now={e.index === 0} role="listitem">
          <span class="ri"><Icon name={p.icon} size={13} /></span>
          <span class="d" title={e.message}><span class="op" class:undo={e.kind !== 'action'}>{p.op}</span>{p.text}</span>
          <span class="end">
            {#if e.index === 0}
              <span class="cnt acc">current</span>
            {:else}
              <span class="sel2" title={e.oid}>{e.oid.slice(0, 7)}</span>
              <button class="ib xs" title="Create a branch at this commit" aria-label="Create a branch at this commit" onclick={() => (branchFrom = { oid: e.oid, name: '' })}><Icon name="branch" size={13} /></button>
              <button class="btn sm" title="Hard reset the current branch to this commit" disabled={repo.busy} onclick={() => hardReset(e)}><Icon name="undo" size={14} />Restore</button>
            {/if}
          </span>
          {#if branchFrom?.oid === e.oid}
            <!-- svelte-ignore a11y_autofocus -->
            <input class="bn" bind:value={branchFrom.name} onkeydown={onBranchKey} onblur={() => (branchFrom = null)} placeholder="new-branch-name, Enter to create" aria-label="New branch name" autofocus />
          {/if}
        </div>
      {/each}
    {/each}
    {#if error}<div class="n err">{error}</div>{/if}
    {#if !loading && !error && entries.length === 0}<div class="n">No reflog entries yet</div>{/if}
    {#if entries.length > 0 && shown.length === 0}<div class="n">No entries match the filter</div>{/if}
  </div>
  <div class="foot">Restore hard-resets the current branch to that point. Stashes, pushes and working-tree edits are not recorded.</div>
</div>

<style>
  .scrim { position: fixed; inset: 0; z-index: 44; }
  .tm { position: fixed; z-index: 45; top: 88px; right: 14px; width: min(540px, calc(100vw - 28px)); max-height: calc(100vh - 150px); display: flex; flex-direction: column; background: var(--panel2); border: 1px solid var(--line3); border-radius: 12px; box-shadow: var(--shadow); overflow: hidden; }
  .tmh { display: flex; align-items: center; gap: 10px; padding: 12px 14px 8px; flex: none; }
  .close { margin-left: auto; }
  .filter { margin: 0 14px 10px; flex: none; }
  .vsub { color: var(--faint); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .plain { flex: 1; overflow: auto; padding: 0 0 8px; border-top: 1px solid var(--line2); min-height: 120px; }
  .foot { padding: 9px 14px; border-top: 1px solid var(--line2); color: var(--faint); font-size: 11.5px; background: var(--panel); flex: none; }
  .rday { padding: 12px 14px 4px; font: 600 9.5px var(--mono); letter-spacing: .12em; text-transform: uppercase; color: var(--faint); }
  .rl { display: grid; grid-template-columns: 24px minmax(0, 1fr) auto; gap: 10px; align-items: center; min-height: 38px; padding: 0 14px; border-bottom: 1px solid var(--line); }
  .rl:hover { background: var(--hover); }
  .ri { width: 24px; height: 24px; border-radius: 6px; display: grid; place-items: center; background: var(--panel); border: 1px solid var(--line3); color: var(--dim); }
  .op { font: 500 10px var(--mono); text-transform: uppercase; letter-spacing: .06em; color: var(--faint); margin-right: 8px; }
  .op.undo { color: var(--amber); }
  .d { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sel2 { font: 400 10.5px var(--mono); color: var(--faint); }
  .end { display: flex; align-items: center; justify-content: flex-end; gap: 6px; }
  .end .ib, .end .btn { opacity: 0; }
  .rl:hover .end .ib, .rl:hover .end .btn, .end:focus-within .ib, .end:focus-within .btn { opacity: 1; }
  .rl.now .ri { background: var(--amber-soft); border-color: var(--amber-line); color: var(--amber); }
  .bn { grid-column: 2 / -1; margin: 0 0 8px; height: 30px; background: var(--bg); border: 1px solid var(--amber-line); border-radius: 7px; padding: 0 10px; outline: 0; box-shadow: 0 0 0 3px var(--amber-soft); }
  .n { padding: 16px; color: var(--faint); font-style: italic; }
  .n.err { color: var(--red); font-style: normal; }
</style>
