<script lang="ts">
  import type { Snippet } from 'svelte';
  import { errorMessage, ipc, type BlameLine } from '../ipc';
  import { highlightLines, languageFor } from '../diff/syntax';
  import { highlighter, loadHighlighter } from '../diff/highlighter.svelte';
  import { settings } from '../settings/settings.svelte';
  import { shortDate } from '../time';

  let {
    root,
    path,
    rev = null,
    onselect,
    lead,
    tools,
  }: { root: string; path: string; rev?: string | null; onselect?: (oid: string) => void; lead?: Snippet; tools?: Snippet } = $props();

  let lines = $state<BlameLine[]>([]);
  let error = $state<string | null>(null);
  let loading = $state(true);
  let seq = 0;

  // Derived so that a new status with the same root does not reload the blame.
  const repoRoot = $derived(root);

  $effect(() => {
    const mine = ++seq;
    loading = true;
    ipc.blame(repoRoot, path, rev).then(
      (l) => {
        if (mine !== seq) return;
        lines = l;
        error = null;
        loading = false;
      },
      (e) => {
        if (mine !== seq) return;
        lines = [];
        error = errorMessage(e);
        loading = false;
      },
    );
  });

  const lang = $derived(settings.data.syntaxHighlight ? languageFor(path) : null);
  $effect(() => {
    if (lang) void loadHighlighter();
  });
  const syntax = $derived(lang && lines.length && highlighter.ready ? highlightLines(lang, lines.map((l) => l.content)) : null);

  const uncommitted = (oid: string) => /^0+$/.test(oid);
  /** Annotate only the first line of each run from the same commit. */
  const starts = (i: number) => i === 0 || lines[i - 1].oid !== lines[i].oid;
</script>

<div class="blame" aria-label="Blame of {path}">
  {#if lead}
    <div class="head compact">{@render lead()}{#if rev}<span class="rev mono">at {rev.slice(0, 7)}</span>{/if}{@render tools?.()}</div>
  {:else}
    <div class="head mono"><span class="path">{path}</span>{#if rev}<span class="rev">at {rev.slice(0, 7)}</span>{/if}</div>
  {/if}
  {#if error}
    <div class="msg err">{error}</div>
  {:else if loading}
    <div class="msg">Loading…</div>
  {:else if lines.length === 0}
    <div class="msg">Empty file</div>
  {:else}
    <div class="body mono">
      {#each lines as l, i (l.line)}
        <div class="row" class:first={starts(i)}>
          <span class="ann">
            {#if starts(i)}
              {#if uncommitted(l.oid)}
                <span class="unc">not committed</span>
              {:else}
                <button class="oid" title={l.summary} onclick={() => onselect?.(l.oid)}>{l.oid.slice(0, 7)}</button>
                <span class="who">{l.author}</span>
                <span class="when">{shortDate(l.time)}</span>
              {/if}
            {/if}
          </span>
          <span class="n">{l.line}</span>
          <span class="code">{#if syntax?.[i]?.length}{#each syntax[i] as p}<span class={p.cls}>{p.text}</span>{/each}{:else}{l.content}{/if}</span>
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .blame { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; }
  .head { padding: 8px 14px; border-bottom: 1px solid var(--line); display: flex; gap: 10px; }
  .head.compact { padding: 7px 10px; gap: 6px; align-items: center; background: var(--bg2); min-height: 46px; }
  .path { flex: 1; }
  .rev { color: var(--faint); }
  .msg { padding: 16px; color: var(--faint); font-style: italic; }
  .msg.err { color: var(--red); font-style: normal; }
  .body { flex: 1; overflow: auto; font-size: 12px; }
  .row { display: grid; grid-template-columns: 290px 44px 1fr; white-space: pre; }
  .row.first { border-top: 1px solid var(--line); }
  .ann { display: flex; gap: 8px; padding: 0 10px; overflow: hidden; color: var(--dim); }
  .oid { color: var(--amber); }
  .oid:hover { text-decoration: underline; }
  .who { overflow: hidden; text-overflow: ellipsis; flex: 1; }
  .when, .n { color: var(--faint); }
  .unc { color: var(--violet); font-style: italic; }
  .n { text-align: right; padding-right: 10px; }
</style>
