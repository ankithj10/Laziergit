<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { fuzzyFilter } from '../lib/filter';
  import { t, type MessageKey } from '../lib/i18n';
  import { registerAction } from '../lib/keymap/actions.svelte';
  import { descriptionParts, githubImage, groupPulls, matchesFilter, searchText, type PrFilter, type PrItem } from '../lib/pulls';
  import { layout } from '../lib/stores/layout.svelte';
  import { prMedia } from '../lib/stores/prMedia.svelte';
  import { GONE, pulls, type PrStateTab } from '../lib/stores/pulls.svelte';
  import { repo } from '../lib/stores/repo.svelte';
  import { authorColor } from '../lib/settings/custom';
  import { settings } from '../lib/settings/settings.svelte';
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
  const current = $derived(pulls.selected === GONE ? undefined : (rows.find((p) => p.url === pulls.selected) ?? rows[0]));
  // Hold on to the request shown as current, so one arriving above it does not take its place.
  $effect(() => {
    if (current && pulls.selected !== current.url) pulls.selected = current.url;
  });

  // Waits a moment, so that moving down the list does not load every request passed on the way.
  $effect(() => {
    const p = current;
    if (!p || !settings.data.prImages) return;
    void p.url;
    void p.updated;
    const wait = setTimeout(() => untrack(() => void prMedia.load(p)), 300);
    return () => clearTimeout(wait);
  });

  let now = $state(Date.now());
  const updated = $derived(pulls.updated ? t('pr.updated', { when: shortDate(pulls.updated / 1000, Math.max(now, pulls.updated)) }) : '');

  // List again when the repository, the state tab or the scope changes (a recent answer is reused).
  $effect(() => {
    void repo.root;
    void pulls.state;
    if (pulls.allRepos) void repo.tabs;
    untrack(() => {
      if (pulls.selected === GONE) pulls.selected = null;
      void pulls.load();
    });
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
    const clock = setInterval(() => (now = Date.now()), 30_000);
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
    return () => {
      clearInterval(clock);
      offs.forEach((o) => o());
    };
  });

  function filterKey(e: KeyboardEvent) {
    if (e.key !== 'ArrowDown' && e.key !== 'Enter' && e.key !== 'Escape') return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Escape') pulls.query = '';
    (rowEl() ?? list).focus();
  }

  function avatarColor(author: string) {
    const custom = authorColor(settings.data.authorColors, author, '');
    if (custom) return custom;
    let h = 0;
    for (const ch of author) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
    return `var(--l${h % 5})`;
  }
  /** "Ada Lovelace" and "ada-l" give two letters, one per part; a single word gives its first two. */
  function initials(author: string) {
    const parts = author.split(/[\s._-]+/).filter(Boolean);
    return (parts.length > 1 ? parts[0][0] + parts[1][0] : (parts[0] ?? '').slice(0, 2)).toUpperCase();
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

  /** The row's dot shows the checks. Azure DevOps reports none, so there it shows the review. */
  function dot(p: PrItem): { text: string; tone: string } {
    if (p.provider === 'azure') return reviewText(p);
    return checksText(p) ?? { text: t('pr.checks.none'), tone: '' };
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
      <button class="ib" aria-label={t('pr.refresh')} title="{t('pr.refresh')} (r)" disabled={pulls.loading} onclick={() => pulls.load(true)}>{#if pulls.loading}<Spinner size={14} />{:else}<Icon name="refresh" />{/if}</button>
    </header>
    {#each pulls.errors as e (e.root)}
      <div class="err" role="alert"><b>{name(e.root)}</b> {e.message}</div>
    {/each}
    <div class="list" data-ctx="prs" tabindex="-1" bind:this={list}>
      {#each groups as g (g.group)}
        <h2 class="lbl">{t(`pr.group.${g.group}`)}</h2>
        {#each g.items as p (p.url)}
          {@const state = dot(p)}
          {@const review = reviewText(p)}
          <button class="row" class:sel={p === current} aria-current={p === current} onclick={() => (pulls.selected = p.url)} onfocus={() => (pulls.selected = p.url)} ondblclick={() => pulls.checkout(p)}>
            <span class="dot {state.tone}" role="img" aria-label={state.text} title={state.text}></span>
            <span class="main">
              <span class="ttl">{p.title} <span class="num">#{p.number}</span></span>
              <span class="br">{#if pulls.allRepos}<span class="rp">{name(p.root)}</span>{/if}<span class="h" title={p.head}>{p.head}</span><span class="arrow">→</span><span class="base" title={p.base}>{p.base}</span></span>
              <span class="by">
                <span class="av" style:background={avatarColor(p.author)} aria-hidden="true">{initials(p.author)}</span>
                <span class="who">{p.author}</span>
                <span class="age">· {when(p)}</span>
                <span class="rv {review.tone}">{review.text}</span>
              </span>
            </span>
          </button>
        {/each}
      {:else}
        <p class="empty">{pulls.loading ? t('pr.loading') : pulls.errors.length ? '' : t('pr.empty')}</p>
      {/each}
    </div>
    {#if updated}<footer class="age-note">{updated}</footer>{/if}
  </section>

  <aside class="card peek" aria-label={t('pr.details')}>
    <!-- Closes the whole inbox, so it sits in the view's top-right corner. -->
    <div class="shut"><button class="ib" aria-label={t('pr.close')} title="{t('pr.close')} (Esc)" onclick={close}><Icon name="x" /></button></div>
    {#if current}
      {@const p = current}
      {@const checks = checksText(p)}
      {@const review = reviewText(p)}
      {@const body = settings.data.prImages ? prMedia.body(p) : undefined}
      {@const description = body?.description ?? p.description}
      <div class="head">
        <h1>{p.title} <span>#{p.number}</span></h1>
        <div class="meta">
          <span class="pill {review.tone}">{review.text}</span>
          <span class="by">
            <span class="av" style:background={avatarColor(p.author)} aria-hidden="true">{initials(p.author)}</span>
            <span class="who">{p.author}</span>
            <!-- Azure DevOps gives the creation time, not the last update. -->
            {#if when(p)}<span class="age">· {p.provider === 'azure' ? when(p) : t('pr.updated', { when: when(p) })}</span>{/if}
          </span>
          <span class="flow"><span class="h">{p.head}</span><span class="arrow">→</span><span>{p.base}</span></span>
          {#if p.fork}<span class="chip">{t('pr.fork')}</span>{/if}
        </div>
        <div class="acts">
          <button class="btn pri" disabled={pulls.busy || repo.busy} onclick={() => pulls.checkout(p)}>{#if pulls.busy}<Spinner size={14} />{:else}<Icon name="checkout" />{/if}{t('pr.act.checkout')} <kbd>Space</kbd></button>
          <button class="btn" disabled={pulls.busy || repo.busy} onclick={() => pulls.worktree(p)}><Icon name="folderOpen" />{t('pr.act.worktree')} <kbd>w</kbd></button>
          <button class="btn" onclick={() => pulls.openInBrowser(p)}><Icon name="external" />{t('pr.browser')} <kbd>o</kbd></button>
          <button class="btn" onclick={() => pulls.copyLink(p)}><Icon name="link" />{t('pr.copy')} <kbd>y</kbd></button>
        </div>
      </div>
      <div class="body">
        <section class="about">
          <h2 class="lbl">{t('pr.description')}</h2>
          {#if !description.trim()}
            <p class="faint">{t('pr.noDescription')}</p>
          {:else if !settings.data.prImages}
            <div class="desc">{description}</div>
          {:else}
            <div class="desc">{#each descriptionParts(description) as part, i (i)}{#if 'text' in part}{part.text}{:else}{@const src = p.provider === 'azure' ? prMedia.image(part.image) : body ? githubImage(part.image, body.image_links) : undefined}{#if src}<img {src} alt={part.alt} referrerpolicy="no-referrer" onerror={() => prMedia.fail(part.image)} />{:else if src === null}<span title={prMedia.error(part.image)}>{part.raw}</span>{#if prMedia.error(part.image)}<span class="bad"> {t('pr.image.failed')}</span>{/if}{:else}<span class="pending">{t('pr.image.loading')}</span>{/if}{/if}{/each}</div>
          {/if}
        </section>
        <dl class="facts">
          {#if checks}<div><dt class="lbl">{t('pr.checks')}</dt><dd class="strong {checks.tone}">{checks.text}</dd></div>{/if}
          {#if p.reviewers.length}
            <div>
              <dt class="lbl">{t('pr.reviewers')}</dt>
              {#each p.reviewers as r (r.name)}
                <dd class="reviewer">
                  <span class="av" style:background={avatarColor(r.name)} aria-hidden="true">{initials(r.name)}</span>
                  <span><span>{r.name}</span><span class="verdict {r.status === 'approved' ? 'good' : r.status === 'changes' ? 'bad' : 'faint'}">{t(r.status === 'approved' ? 'pr.approved' : r.status === 'changes' ? 'pr.changes' : 'pr.pending')}{#if p.provider === 'azure'} · {t(r.required ? 'pr.required' : 'pr.optional')}{/if}</span></span>
                </dd>
              {/each}
            </div>
          {/if}
          {#if p.files != null}<div><dt class="lbl">{t('pr.size')}</dt><dd><span class="mono good">+{p.additions}</span> <span class="mono bad">−{p.deletions}</span> {t('pr.files', { n: p.files })}</dd></div>{/if}
          <!-- Only a known conflict is shown: the host may not have worked out yet whether it merges. -->
          {#if p.conflicts}<div><dt class="lbl">{t('pr.merge')}</dt><dd class="bad">{t('pr.conflicts')}</dd></div>{/if}
        </dl>
      </div>
    {/if}
  </aside>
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
  .middle { width: 560px; flex: none; display: flex; flex-direction: column; overflow: hidden; }
  header { display: flex; gap: 6px; padding: 10px 12px; border-bottom: 1px solid var(--line); }
  header .field { flex: 1; min-width: 0; }
  .age-note { padding: 6px 14px; border-top: 1px solid var(--line); font: 10.5px var(--mono); color: var(--faint); }
  .err { padding: 9px 14px; border-bottom: 1px solid var(--line); background: var(--del); white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; }
  .list { flex: 1; overflow: auto; outline: none; }
  .list h2 { padding: 10px 14px 6px; border-bottom: 1px solid var(--line); background: var(--bg2); }
  .row { display: flex; gap: 10px; width: 100%; padding: 12px 14px; border-bottom: 1px solid var(--line); text-align: left; }
  .row:hover { background: var(--hover); }
  .row.sel { background: var(--sel); box-shadow: inset 3px 0 var(--amber); }
  .dot { width: 8px; height: 8px; flex: none; margin-top: 5px; border-radius: 50%; background: var(--line3); }
  .dot.good { background: var(--green); } .dot.warn { background: var(--amber); } .dot.bad { background: var(--red); }
  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 5px; }
  .ttl { font-weight: 600; line-height: 1.35; overflow-wrap: anywhere; }
  .num { font: 400 11px var(--mono); color: var(--faint); white-space: nowrap; }
  .br { display: flex; gap: 6px; min-width: 0; white-space: nowrap; font: 10.5px var(--mono); color: var(--faint); }
  .br > span { overflow: hidden; text-overflow: ellipsis; }
  .br .h { min-width: 0; color: var(--cyan); }
  .br .arrow { flex: none; }
  .br .base { flex: none; max-width: 45%; color: var(--ink); }
  .br .rp { flex: none; max-width: 30%; color: var(--dim); }
  .by { display: flex; align-items: center; gap: 7px; min-width: 0; white-space: nowrap; }
  .av { width: 20px; height: 20px; flex: none; display: grid; place-items: center; border-radius: 50%; font-size: 9px; font-weight: 700; color: var(--on-lane); }
  .who { min-width: 0; overflow: hidden; text-overflow: ellipsis; font-weight: 600; font-size: 12.5px; }
  .age { flex: none; font-size: 12px; color: var(--faint); }
  .rv { flex: none; margin-left: auto; font-size: 12px; color: var(--dim); }
  .good { color: var(--green); } .warn { color: var(--amber); } .bad { color: var(--red); } .faint { color: var(--faint); }
  .rv.good { color: var(--green); } .rv.warn { color: var(--amber); } .rv.bad { color: var(--red); }
  .empty { padding: 28px; text-align: center; color: var(--faint); }

  .shut { position: absolute; top: 10px; right: 10px; z-index: 1; user-select: none; }
  .peek { position: relative; flex: 1; display: flex; flex-direction: column; overflow: hidden; user-select: text; container-type: inline-size; }
  .head { display: flex; flex-direction: column; gap: 14px; max-height: 60%; overflow: auto; flex: none; padding: 22px 28px 18px; border-bottom: 1px solid var(--line2); }
  h1 { padding-right: 28px; font: 600 22px/1.3 var(--display); overflow-wrap: anywhere; }
  h1 span { font-weight: 500; color: var(--faint); }
  .meta { display: flex; align-items: center; flex-wrap: wrap; gap: 8px 14px; min-width: 0; }
  .meta .by { max-width: 100%; }
  .pill { padding: 3px 10px; border-radius: 99px; font-size: 11.5px; font-weight: 700; color: var(--dim); background: var(--panel2); }
  .pill.good { color: var(--green); background: color-mix(in srgb, var(--green) 13%, transparent); }
  .pill.warn { color: var(--amber); background: var(--amber-soft); }
  .pill.bad { color: var(--red); background: color-mix(in srgb, var(--red) 13%, transparent); }
  .flow { display: flex; flex-wrap: wrap; gap: 6px; min-width: 0; font: 10.5px var(--mono); overflow-wrap: anywhere; }
  .flow .h { color: var(--cyan); }
  .flow .arrow { color: var(--faint); }
  .acts { display: flex; flex-wrap: wrap; gap: 8px; }
  .body { flex: 1; min-height: 0; display: flex; background: var(--bg2); }
  .about { flex: 1; min-width: 0; overflow: auto; padding: 20px 28px; }
  .about .lbl { margin-bottom: 10px; }
  .desc { max-width: 72ch; line-height: 1.65; color: var(--dim); white-space: pre-wrap; overflow-wrap: anywhere; }
  .desc img { display: block; max-width: 100%; height: auto; margin: 8px 0; border: 1px solid var(--line2); border-radius: 8px; }
  .pending { display: inline-block; padding: 8px 12px; border: 1px dashed var(--line3); border-radius: 8px; color: var(--faint); }
  .facts { width: 230px; flex: none; display: flex; flex-direction: column; gap: 20px; margin: 0; overflow: auto; padding: 20px; border-left: 1px solid var(--line); }
  .facts:empty { display: none; }
  dt { margin-bottom: 6px; }
  dd { margin: 0; overflow-wrap: anywhere; }
  .strong { font-weight: 600; }
  .reviewer { display: flex; align-items: center; gap: 8px; }
  .reviewer + .reviewer { margin-top: 8px; }
  .reviewer > span:last-child { min-width: 0; display: flex; flex-direction: column; }
  .verdict { font-size: 12px; }

  /* A narrow panel stacks the facts under the description and scrolls them as one. */
  @container (max-width: 560px) {
    .head { padding: 14px 16px 12px; }
    .body { flex-direction: column; overflow: auto; }
    .about { flex: none; overflow: visible; padding: 16px; }
    .facts { width: auto; overflow: visible; padding: 16px; border-left: 0; border-top: 1px solid var(--line); }
  }
  @container app (max-width: 1000px) {
    .rail { width: 160px; }
    .middle { width: 320px; }
    .age-note { display: none; }
    .seg { flex-direction: column; align-self: stretch; }
    .seg > button { justify-content: center; }
  }
</style>
