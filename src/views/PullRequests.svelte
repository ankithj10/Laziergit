<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { fuzzyFilter } from '../lib/filter';
  import { t, type MessageKey } from '../lib/i18n';
  import { registerAction } from '../lib/keymap/actions.svelte';
  import { groupPulls, matchesFilter, searchText, type PrFilter, type PrItem } from '../lib/pulls';
  import { layout } from '../lib/stores/layout.svelte';
  import { pulls, type PrStateTab } from '../lib/stores/pulls.svelte';
  import { repo } from '../lib/stores/repo.svelte';
  import { shortDate } from '../lib/time';
  import Icon from '../lib/ui/Icon.svelte';
  import Spinner from '../lib/ui/Spinner.svelte';

  const FILTERS: { id: PrFilter; label: MessageKey }[] = [
    { id: 'all', label: 'pr.filter.all' },
    { id: 'review', label: 'pr.filter.review' },
    { id: 'assigned', label: 'pr.filter.assigned' },
    { id: 'mine', label: 'pr.filter.mine' },
    { id: 'mentioned', label: 'pr.filter.mentioned' },
  ];
  const STATES: { id: PrStateTab; label: MessageKey }[] = [
    { id: 'open', label: 'pr.state.open' },
    { id: 'merged', label: 'pr.state.merged' },
    { id: 'closed', label: 'pr.state.closed' },
  ];

  const name = (root: string) => root.split(/[\\/]/).filter(Boolean).pop() ?? root;
  const when = (p: PrItem) => (Date.parse(p.updated) ? shortDate(Date.parse(p.updated) / 1000) : '');

  const all = $derived(pulls.items);
  // Azure DevOps has no mentions to filter by.
  const filters = $derived(FILTERS.filter((f) => f.id !== 'mentioned' || !all.length || all.some((p) => p.provider !== 'azure')));
  const matching = $derived(fuzzyFilter(all.filter((p) => matchesFilter(p, pulls.filter)), pulls.query, searchText));
  const groups = $derived(groupPulls(matching));
  const rows = $derived(groups.flatMap((g) => g.items));
  const current = $derived(rows.find((p) => p.url === pulls.selected) ?? rows[0]);

  // List again when the repository, the state tab or the scope changes (a recent answer is reused).
  $effect(() => {
    void repo.root;
    void pulls.state;
    if (pulls.allRepos) void repo.tabs;
    untrack(() => void pulls.load());
  });

  let list: HTMLElement;
  const rowEl = () => list.querySelector<HTMLElement>('.row.sel');

  async function move(step: number) {
    const i = rows.findIndex((p) => p === current);
    const next = rows[Math.max(0, Math.min(rows.length - 1, i + step))];
    if (!next) return;
    pulls.selected = next.url;
    await tick();
    rowEl()?.focus();
  }

  const close = () => (layout.prs = false);
  const on = (run: (p: PrItem) => unknown) => () => {
    if (current) void run(current);
  };

  onMount(() => {
    const act = (id: string, title: MessageKey, keys: string[], run: () => void, hint?: MessageKey) =>
      registerAction({ id: `prs.${id}`, title: t(title), keys, context: 'prs', hint: hint ? t(hint) : undefined, run });
    const offs = [
      act('checkout', 'pr.act.checkout', ['space'], on((p) => pulls.checkout(p)), 'pr.hint.checkout'),
      act('worktree', 'pr.act.worktree', ['w'], on((p) => pulls.worktree(p)), 'pr.hint.worktree'),
      act('browser', 'pr.act.browser', ['o', 'enter'], on((p) => pulls.openInBrowser(p)), 'pr.hint.browser'),
      act('copy', 'pr.act.copy', ['y'], on((p) => pulls.copyLink(p)), 'pr.hint.copy'),
      act('refresh', 'pr.act.refresh', ['r'], () => void pulls.load(true), 'pr.hint.refresh'),
      act('next', 'pr.act.next', ['j', 'arrowdown'], () => void move(1)),
      act('prev', 'pr.act.prev', ['k', 'arrowup'], () => void move(-1)),
      act('close', 'pr.act.close', ['escape'], close),
    ];
    // Keys act on the list at once, without a first click.
    (rowEl() ?? list).focus();
    return () => offs.forEach((o) => o());
  });

  function filterKey(e: KeyboardEvent) {
    if (e.key !== 'ArrowDown' && e.key !== 'Enter' && e.key !== 'Escape') return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Escape') pulls.query = '';
    (rowEl() ?? list).focus();
  }

  function checksText(p: PrItem): { text: string; tone: string } | null {
    const c = p.checks;
    if (!c) return null;
    if (c.failed) return { text: t('pr.checks.failed', { n: c.failed }), tone: 'bad' };
    if (c.running) return { text: t('pr.checks.running', { n: c.passed, total: c.passed + c.running }), tone: 'warn' };
    return { text: t('pr.checks.passed', { n: c.passed }), tone: 'good' };
  }

  function reviewText(p: PrItem): { text: string; tone: string } {
    if (p.state !== 'OPEN') return { text: t(p.state === 'MERGED' ? 'pr.state.merged' : 'pr.state.closed'), tone: '' };
    if (p.draft) return { text: t('pr.draft'), tone: '' };
    if (p.conflicts) return { text: t('pr.conflicts'), tone: 'bad' };
    if (p.review_requested) return { text: t('pr.yourReview'), tone: 'warn' };
    if (p.review === 'changes') return { text: t('pr.changes'), tone: 'bad' };
    if (p.review === 'approved') return { text: t('pr.approved'), tone: 'good' };
    return { text: t('pr.waiting'), tone: '' };
  }
</script>

<div class="prs">
  <nav class="card rail" aria-label={t('pr.filters')}>
    <div class="lbl">{t('pr.title')}</div>
    {#each filters as f (f.id)}
      <button class="opt" class:on={pulls.filter === f.id} aria-pressed={pulls.filter === f.id} onclick={() => (pulls.filter = f.id)}>
        <span>{t(f.label)}</span><span class="n">{all.filter((p) => matchesFilter(p, f.id)).length}</span>
      </button>
    {/each}
    <div class="lbl gap">{t('pr.scope')}</div>
    <button class="opt" class:on={!pulls.allRepos} aria-pressed={!pulls.allRepos} onclick={() => (pulls.allRepos = false)}><span>{t('pr.scope.this')}</span></button>
    <button class="opt" class:on={pulls.allRepos} aria-pressed={pulls.allRepos} onclick={() => (pulls.allRepos = true)}><span>{t('pr.scope.all')}</span><span class="n">{repo.tabs.length}</span></button>
    <div class="lbl gap">{t('pr.stateLabel')}</div>
    <div class="seg">
      {#each STATES as s (s.id)}
        <button class:on={pulls.state === s.id} aria-pressed={pulls.state === s.id} onclick={() => (pulls.state = s.id)}>{t(s.label)}</button>
      {/each}
    </div>
  </nav>

  <section class="card middle">
    <header>
      <div class="field">
        <Icon name="search" size={14} />
        <input data-filter bind:value={pulls.query} placeholder={t('pr.search')} aria-label={t('pr.search')} onkeydown={filterKey} />
        <kbd>/</kbd>
      </div>
      <button class="btn" disabled={pulls.loading} onclick={() => pulls.load(true)}>{#if pulls.loading}<Spinner size={14} />{:else}<Icon name="refresh" />{/if}{t('pr.refresh')}</button>
      <button class="ib" aria-label={t('pr.close')} title="{t('pr.close')} (Esc)" onclick={close}><Icon name="x" /></button>
    </header>
    {#each pulls.errors as e (e.root)}
      <div class="err" role="alert"><b>{name(e.root)}</b> {e.message}</div>
    {/each}
    <div class="list" data-ctx="prs" tabindex="-1" bind:this={list}>
      {#each groups as g (g.group)}
        <h2 class="lbl">{t(`pr.group.${g.group}`)}</h2>
        {#each g.items as p (p.url)}
          {@const checks = checksText(p)}
          {@const review = reviewText(p)}
          <button class="row" class:sel={p === current} aria-current={p === current} onclick={() => (pulls.selected = p.url)} onfocus={() => (pulls.selected = p.url)} ondblclick={() => pulls.checkout(p)}>
            <span class="av" aria-hidden="true">{p.author.slice(0, 2).toUpperCase()}</span>
            <span class="main">
              <span class="ttl"><span class="t">{p.title}</span><span class="num">#{p.number}</span></span>
              <span class="br">{#if pulls.allRepos}<span class="rp">{name(p.root)}</span>{/if}<span class="h">{p.head}</span><span>→ {p.base}</span></span>
            </span>
            <span class="st">
              {#if checks}<span class={checks.tone}>{checks.text}</span>{/if}
              <span class={review.tone}>{review.text}</span>
            </span>
            <span class="age">{when(p)}</span>
          </button>
        {/each}
      {:else}
        <p class="empty">{pulls.loading ? t('pr.loading') : pulls.errors.length ? '' : t('pr.empty')}</p>
      {/each}
    </div>
  </section>

  {#if current}
    {@const p = current}
    {@const checks = checksText(p)}
    <aside class="card peek" aria-label={t('pr.details')}>
      <div class="ids"><span class="chip">{p.draft ? t('pr.draft').toUpperCase() : p.state}</span><span class="num">#{p.number}</span></div>
      <h1>{p.title}</h1>
      <dl>
        <dt>{t('pr.author')}</dt><dd>{p.author}</dd>
        <dt>{t('pr.branch')}</dt><dd class="mono">{p.head} → {p.base}{#if p.fork}<span class="chip">{t('pr.fork')}</span>{/if}</dd>
        {#if p.reviewers.length}
          <dt>{t('pr.reviewers')}</dt>
          <dd>{#each p.reviewers as r (r.name)}<span class="who">{r.name} <span class={r.status === 'approved' ? 'good' : r.status === 'changes' ? 'bad' : 'faint'}>{t(r.status === 'approved' ? 'pr.approved' : r.status === 'changes' ? 'pr.changes' : 'pr.pending')}</span></span>{/each}</dd>
        {/if}
        {#if checks}<dt>{t('pr.checks')}</dt><dd class={checks.tone}>{checks.text}</dd>{/if}
        {#if p.files != null}<dt>{t('pr.size')}</dt><dd><span class="mono good">+{p.additions}</span> <span class="mono bad">−{p.deletions}</span> {t('pr.files', { n: p.files })}</dd>{/if}
        {#if p.conflicts}<dt>{t('pr.merge')}</dt><dd class="bad">{t('pr.conflicts')}</dd>{/if}
      </dl>
      {#if p.description.trim()}<div class="desc">{p.description}</div>{/if}
      <div class="acts">
        <button class="btn pri" disabled={pulls.busy || repo.busy} onclick={() => pulls.checkout(p)}>{#if pulls.busy}<Spinner size={14} />{:else}<Icon name="checkout" />{/if}{t('pr.act.checkout')} <kbd>Space</kbd></button>
        <button class="btn" disabled={pulls.busy || repo.busy} onclick={() => pulls.worktree(p)}><Icon name="folderOpen" />{t('pr.act.worktree')} <kbd>w</kbd></button>
        <div class="two">
          <button class="btn" onclick={() => pulls.openInBrowser(p)}><Icon name="external" />{t('pr.browser')} <kbd>o</kbd></button>
          <button class="btn" onclick={() => pulls.copyLink(p)}><Icon name="link" />{t('pr.copy')} <kbd>y</kbd></button>
        </div>
      </div>
    </aside>
  {/if}
</div>

<style>
  .prs { flex: 1; min-height: 0; display: flex; gap: 10px; }
  .card { min-width: 0; min-height: 0; border: 1px solid var(--line2); border-radius: 10px; background: var(--panel); }
  .lbl { font-size: 10.5px; font-weight: 500; color: var(--faint); text-transform: uppercase; letter-spacing: .07em; }
  .rail { width: 210px; flex: none; display: flex; flex-direction: column; gap: 3px; padding: 14px 12px; overflow: auto; }
  .rail .lbl { padding: 0 8px 4px; }
  .rail .gap { margin-top: 14px; }
  .opt { display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 6px 8px; border-radius: 7px; color: var(--dim); text-align: left; }
  .opt:hover { background: var(--hover); color: var(--ink); }
  .opt.on { background: var(--sel); color: var(--ink); font-weight: 600; }
  .n { font: 600 10.5px var(--mono); color: var(--faint); }
  .opt.on .n { color: var(--amber); }
  .seg { align-self: flex-start; }
  .middle { flex: 1; display: flex; flex-direction: column; overflow: hidden; }
  header { display: flex; gap: 8px; padding: 10px 12px; border-bottom: 1px solid var(--line); }
  header .field { flex: 1; min-width: 0; }
  .err { padding: 9px 14px; border-bottom: 1px solid var(--line); background: var(--del); white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; }
  .list { flex: 1; overflow: auto; outline: none; }
  h2 { padding: 10px 14px 6px; border-bottom: 1px solid var(--line); background: var(--bg2); }
  .row { display: flex; align-items: center; gap: 12px; width: 100%; padding: 10px 14px; border-bottom: 1px solid var(--line); text-align: left; }
  .row:hover { background: var(--hover); }
  .row.sel { background: var(--sel); box-shadow: inset 3px 0 var(--amber); }
  .av { width: 24px; height: 24px; flex: none; display: grid; place-items: center; border-radius: 50%; background: var(--panel2); font-size: 10px; font-weight: 700; color: var(--dim); }
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .ttl, .br { display: flex; align-items: baseline; gap: 8px; min-width: 0; white-space: nowrap; }
  .t { overflow: hidden; text-overflow: ellipsis; font-weight: 600; }
  .num { flex: none; font: 11px var(--mono); color: var(--faint); }
  .br { font: 10.5px var(--mono); color: var(--faint); overflow: hidden; }
  .br .h { color: var(--cyan); overflow: hidden; text-overflow: ellipsis; }
  .st { width: 132px; flex: none; display: flex; flex-direction: column; font-size: 12px; color: var(--dim); }
  .age { width: 62px; flex: none; text-align: right; font: 10.5px var(--mono); color: var(--faint); }
  .good { color: var(--green); } .warn { color: var(--amber); } .bad { color: var(--red); } .faint { color: var(--faint); }
  .empty { padding: 28px; text-align: center; color: var(--faint); }
  .peek { width: 320px; flex: none; display: flex; flex-direction: column; gap: 12px; padding: 16px; overflow: auto; user-select: text; }
  .ids { display: flex; align-items: center; gap: 8px; }
  h1 { font: 600 16px var(--display); overflow-wrap: anywhere; }
  dl { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 7px 14px; }
  dt { color: var(--faint); }
  dd { margin: 0; overflow-wrap: anywhere; }
  .who { display: block; }
  dd .chip { margin-left: 6px; }
  .desc { flex: 1 0 90px; min-height: 90px; overflow: auto; padding: 10px; border: 1px solid var(--line); border-radius: 8px; background: var(--bg2); color: var(--dim); font-size: 12px; white-space: pre-wrap; overflow-wrap: anywhere; }
  .acts { display: flex; flex-direction: column; gap: 8px; margin-top: auto; }
  .acts .btn { justify-content: center; flex: none; }
  .two { display: flex; gap: 8px; }
  .two .btn { flex: 1; }
  @container app (max-width: 1000px) {
    .rail { width: 160px; }
    .peek { width: 250px; }
    .age, .st { display: none; }
    .seg { flex-direction: column; align-self: stretch; }
    .seg > button { justify-content: center; }
    .two { flex-direction: column; }
    .two .btn { flex: none; }
  }
</style>
