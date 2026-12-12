<script lang="ts">
  import { errorMessage, ipc, type TodoAction, type TodoItem } from '../ipc';
  import { repo } from '../stores/repo.svelte';

  /** `start`: rebase from that commit; `onto`: replay the branch's own commits onto another branch. */
  let { start, onto, onclose }: { start?: string; onto?: string; onclose: () => void } = $props();

  /** Newest first, like the history list; the oldest row is the last one. */
  let rows = $state<TodoItem[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let dragFrom = $state<number | null>(null);
  /** Commit order as loaded, to tell whether anything was reordered. */
  let original: string[] = [];
  let initial: TodoItem[] = [];
  /** Keyboard cursor, the selection and the anchor a Shift-click range grows from. */
  let cursor = $state(0);
  let anchor = 0;
  let selected = $state<Set<number>>(new Set([0]));

  const ACTIONS: { id: TodoAction; key: string; hint: string }[] = [
    { id: 'pick', key: 'p', hint: 'keep as is' },
    { id: 'reword', key: 'r', hint: 'keep changes, new message' },
    { id: 'edit', key: 'e', hint: 'stop here to amend, then continue' },
    { id: 'squash', key: 's', hint: 'meld into the commit below, combining messages' },
    { id: 'fixup', key: 'f', hint: 'meld into the commit below, dropping this message' },
    { id: 'drop', key: 'd', hint: 'remove the commit' },
  ];

  $effect(() => {
    const root = repo.root;
    if (!root) return;
    loading = true;
    (onto ? ipc.rebasePlanOnto(root, onto) : ipc.rebasePlan(root, start ?? ''))
      .then((plan) => {
        rows = plan.reverse();
        original = rows.map((r) => r.oid);
        initial = rows.map((r) => ({ ...r }));
      })
      .catch((e) => (error = errorMessage(e)))
      .finally(() => (loading = false));
  });

  const problem = $derived.by(() => {
    const oldest = [...rows].reverse().find((r) => r.action !== 'drop');
    if (oldest && (oldest.action === 'squash' || oldest.action === 'fixup')) {
      return `"${oldest.subject}" is the oldest kept commit, so there is nothing below it to ${oldest.action} into.`;
    }
    const blank = rows.find((r) => r.action === 'reword' && !(r.message ?? '').trim());
    if (blank) return `Enter a new message for "${blank.subject}".`;
    if (rows.length && rows.every((r) => r.action === 'drop')) return 'Every commit is dropped.';
    return null;
  });
  const changed = $derived(rows.some((r) => r.action !== 'pick') || rows.some((r, i) => r.oid !== original[i]));
  const branch = $derived(repo.status?.branch.head ?? 'HEAD');

  async function setAction(i: number, action: TodoAction) {
    const row = rows[i];
    row.action = action;
    if (action === 'reword' && row.message == null && repo.root) {
      try {
        row.message = await ipc.commitMessage(repo.root, row.oid);
      } catch (e) {
        error = errorMessage(e);
      }
    }
  }

  /** Set the action on every selected row (or just row `i` when it is not part of the selection). */
  function applyAction(action: TodoAction, i?: number) {
    if (i !== undefined && !selected.has(i)) select(i);
    for (const j of selected) void setAction(j, action);
  }

  function select(i: number, e?: { shiftKey: boolean; ctrlKey: boolean; metaKey: boolean }) {
    if (e?.shiftKey) {
      const [a, b] = [Math.min(anchor, i), Math.max(anchor, i)];
      selected = new Set(Array.from({ length: b - a + 1 }, (_, k) => a + k));
    } else if (e?.ctrlKey || e?.metaKey) {
      const next = new Set(selected);
      if (!next.delete(i)) next.add(i);
      selected = next;
      anchor = i;
    } else {
      selected = new Set([i]);
      anchor = i;
    }
    cursor = i;
  }

  /** Move the selected block up (towards the newest) or down. A split selection is left alone. */
  function moveSelection(by: -1 | 1) {
    const idx = [...selected].sort((a, b) => a - b);
    if (!idx.length) return;
    const lo = idx[0];
    const hi = idx[idx.length - 1];
    if (hi - lo + 1 !== idx.length || lo + by < 0 || hi + by >= rows.length) return;
    const block = rows.splice(lo, idx.length);
    rows.splice(lo + by, 0, ...block);
    selected = new Set(idx.map((i) => i + by));
    cursor += by;
    anchor = cursor;
  }

  function drop(to: number) {
    if (dragFrom === null || dragFrom === to) return;
    const [r] = rows.splice(dragFrom, 1);
    rows.splice(to, 0, r);
    selected = new Set([to]);
    cursor = anchor = to;
    dragFrom = null;
  }

  function reset() {
    rows = initial.map((r) => ({ ...r }));
    selected = new Set([0]);
    cursor = anchor = 0;
  }

  async function apply() {
    // Back to git's order: oldest first.
    const items = [...rows].reverse().map((r) => ({ ...r, message: r.action === 'reword' ? r.message : null }));
    if (await (onto ? repo.rebaseInteractiveOnto(onto, items) : repo.rebaseInteractive(start ?? '', items))) onclose();
    else error = repo.error;
  }

  function onkey(e: KeyboardEvent) {
    const t = e.target as HTMLElement;
    if (t instanceof HTMLTextAreaElement || t instanceof HTMLInputElement) {
      if (e.key === 'Escape') t.blur();
      return;
    }
    if (e.key === 'Escape') return onclose();
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
      if (!problem && changed && !repo.busy) void apply();
      return;
    }
    if (e.ctrlKey || e.metaKey) return;
    if (e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
      e.preventDefault();
      return moveSelection(e.key === 'ArrowUp' ? -1 : 1);
    }
    if (e.key === 'j' || e.key === 'ArrowDown') {
      e.preventDefault();
      return select(Math.min(rows.length - 1, cursor + 1), e);
    }
    if (e.key === 'k' || e.key === 'ArrowUp') {
      e.preventDefault();
      return select(Math.max(0, cursor - 1), e);
    }
    const a = ACTIONS.find((x) => x.key === e.key.toLowerCase());
    if (a && rows.length) {
      e.preventDefault();
      applyAction(a.id);
    }
  }
</script>

<svelte:window onkeydown={onkey} />

<div class="scrim" role="presentation" onclick={onclose}>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div class="board" role="dialog" aria-modal="true" aria-label="Interactive rebase" tabindex="-1" onclick={(e) => e.stopPropagation()}>
    <header>
      <h3>Interactive rebase</h3>
      <div class="branchline">
        <span class="pill cur">{branch}</span>
        {#if onto}<span>onto</span><span class="pill">{onto}</span>{/if}
        <span>·</span><span>{rows.length} commit{rows.length === 1 ? '' : 's'}</span>
        <span>·</span><span>old tip saved to <span class="mono">refs/lazier-git/backup/</span></span>
      </div>
    </header>
    <div class="rows" role="listbox" aria-multiselectable="true" aria-label="Commits, newest first">
      {#if loading}<div class="note">Loading…</div>{/if}
      {#each rows as r, i (r.oid)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          class="row {r.action}"
          class:sel={selected.has(i)}
          class:cur={cursor === i}
          role="option"
          aria-selected={selected.has(i)}
          tabindex="-1"
          draggable="true"
          onclick={(e) => select(i, e)}
          ondragstart={() => (dragFrom = i)}
          ondragover={(e) => e.preventDefault()}
          ondrop={() => drop(i)}
          ondragend={() => (dragFrom = null)}
        >
          <span class="grip" aria-hidden="true">⋮⋮</span>
          <span class="chips" role="group" aria-label="Action for {r.subject}">
            {#each ACTIONS as a (a.id)}
              <button
                class="chip {a.id}"
                class:on={r.action === a.id}
                aria-pressed={r.action === a.id}
                title="{a.id} ({a.key}): {a.hint}"
                onclick={(e) => { e.stopPropagation(); applyAction(a.id, i); }}
              >{a.id}</button>
            {/each}
          </span>
          <span class="oid mono">{r.oid.slice(0, 7)}</span>
          <span class="sub">
            {r.action === 'reword' && r.message ? r.message.split('\n')[0] : r.subject}
            {#if r.action === 'squash' || r.action === 'fixup'}<span class="into">⤵ into the commit below</span>{/if}
          </span>
          {#if r.action === 'reword'}
            <!-- svelte-ignore a11y_autofocus -->
            <textarea class="msg" rows="3" bind:value={r.message} onclick={(e) => e.stopPropagation()} aria-label="New message for {r.subject}"></textarea>
          {/if}
        </div>
      {/each}
    </div>
    <div class="hints">
      <span><kbd>j</kbd><kbd>k</kbd> move cursor</span>
      <span><kbd>p</kbd><kbd>r</kbd><kbd>e</kbd><kbd>s</kbd><kbd>f</kbd><kbd>d</kbd> set action on selection</span>
      <span><kbd>Alt</kbd>+<kbd>↑</kbd><kbd>↓</kbd> reorder</span>
      <span><kbd>Shift</kbd>+click range</span>
    </div>
    <footer>
      <div class="grow">
        {#if problem}<span class="warn">{problem}</span>{/if}
        {#if error}<span class="err">{error}</span>{/if}
      </div>
      <button class="btn" disabled={!changed} onclick={reset}>Reset</button>
      <button class="btn" onclick={onclose}>Cancel <kbd>Esc</kbd></button>
      <button class="btn pri" disabled={!!problem || !changed || repo.busy} onclick={apply}>Start rebase <kbd>Ctrl+↵</kbd></button>
    </footer>
  </div>
</div>

<style>
  .scrim { position: fixed; inset: 0; z-index: 70; background: rgba(0,0,0,.55); display: grid; place-items: center; }
  .board { width: min(900px, 94vw); max-height: 88vh; display: flex; flex-direction: column; background: var(--panel); border: 1px solid var(--line2); border-radius: 14px; padding: 18px; gap: 12px; }
  h3 { font: 600 18px var(--display); letter-spacing: -.01em; }
  .branchline { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; margin-top: 8px; font-size: 12px; color: var(--dim); }
  .pill { font: 600 11px var(--mono); padding: 2px 8px; border-radius: 99px; border: 1px solid var(--line3); color: var(--ink); background: var(--bg); }
  .pill.cur { border-color: var(--green); color: var(--green); }

  .rows { overflow: auto; border: 1px solid var(--line); border-radius: 10px; background: var(--bg2); }
  .row { display: grid; grid-template-columns: 16px auto 62px 1fr; align-items: center; gap: 10px; padding: 7px 12px; border-bottom: 1px solid var(--line); cursor: pointer; user-select: none; }
  .row:last-child { border-bottom: 0; }
  .row:hover { background: rgba(255,255,255,.025); }
  .row.sel { background: rgba(167,139,250,.10); box-shadow: inset 2px 0 0 var(--violet); }
  .row.cur { outline: 1px solid var(--line3); outline-offset: -1px; }
  .row.drop .sub { text-decoration: line-through; }
  .row.drop { opacity: .55; }
  .grip { color: var(--faint); cursor: grab; letter-spacing: -2px; }
  .oid { color: var(--faint); font-size: 11px; }
  .sub { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .into { margin-left: 8px; font-size: 11px; color: var(--violet); }
  .row.fixup .into { color: var(--pink); }

  .chips { display: flex; gap: 3px; background: var(--bg); padding: 3px; border-radius: 8px; border: 1px solid var(--line2); }
  .chip { width: 58px; height: 24px; border-radius: 5px; font: 600 11px var(--mono); color: var(--faint); cursor: pointer; }
  .chip:hover { background: var(--panel2); color: var(--ink); }
  .chip.on { color: var(--c); background: color-mix(in srgb, var(--c) 22%, transparent); box-shadow: 0 0 0 1px color-mix(in srgb, var(--c) 55%, transparent) inset; }
  .chip.pick { --c: var(--dim); }
  .chip.reword { --c: var(--amber); }
  .chip.edit { --c: var(--cyan); }
  .chip.squash { --c: var(--violet); }
  .chip.fixup { --c: var(--pink); }
  .chip.drop { --c: var(--red); }

  .msg { grid-column: 3 / -1; width: 100%; background: var(--bg); border: 1px solid var(--amber); border-radius: 8px; padding: 6px 8px; color: var(--ink); font: 12px var(--mono); resize: vertical; user-select: text; cursor: text; }
  .note { padding: 10px 14px; color: var(--faint); font-style: italic; }

  .hints { display: flex; flex-wrap: wrap; gap: 14px; color: var(--faint); font-size: 11px; }
  .hints span { display: inline-flex; gap: 4px; align-items: center; }
  kbd { font: 600 10px var(--mono); border: 1px solid var(--line3); border-bottom-width: 2px; border-radius: 4px; padding: 0 5px; color: var(--dim); background: var(--bg); }

  footer { display: flex; align-items: center; gap: 10px; }
  footer .grow { flex: 1; font-size: 12px; display: flex; flex-direction: column; gap: 2px; }
  .warn { color: var(--amber); }
  .err { color: var(--red); }
  .btn kbd { color: inherit; background: none; border-color: rgba(128,128,128,.4); margin-left: 4px; }
  .btn[disabled] { opacity: .4; cursor: default; }
</style>
