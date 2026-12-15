<script lang="ts">
  import { onMount } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import { t } from '../i18n';
  import { ipc, type OrphanBranch } from '../ipc';
  import { confirmDialog } from '../stores/confirm.svelte';
  import { repo } from '../stores/repo.svelte';
  import { shortDate } from '../time';
  import Spinner from './Spinner.svelte';

  let { onclose }: { onclose: () => void } = $props();

  /** The repository this popup was opened on. */
  const root = repo.root;
  /** Long-lived branches start unticked: a local-only `main` is rarely rubbish. */
  const TRUNKS = ['main', 'master', 'develop'];
  const NAMES_SHOWN = 8;

  let list = $state.raw<OrphanBranch[] | null>(null);
  /** Names the user wants to keep; everything else is deleted. */
  const kept = new SvelteSet<string>();
  let failure = $state<string | null>(null);
  let busy = $state(false);

  const selected = $derived((list ?? []).filter((b) => !kept.has(b.name)));
  const gone = $derived((list ?? []).filter((b) => b.gone).length);
  const risky = $derived((list ?? []).filter((b) => b.unpushed > 0).length);

  async function load() {
    if (!root) return;
    try {
      const next = await ipc.orphanBranches(root);
      // Only branches not listed before get the default, so a rescan keeps the user's ticks.
      const seen = new Set((list ?? []).map((b) => b.name));
      for (const b of next) if (!seen.has(b.name) && TRUNKS.includes(b.name)) kept.add(b.name);
      list = next;
    } catch (e) {
      failure = e && typeof e === 'object' && 'message' in e ? String(e.message) : String(e);
      list ??= [];
    }
  }

  onMount(() => void load());

  function toggle(name: string) {
    if (!kept.delete(name)) kept.add(name);
  }

  function toggleAll() {
    if (selected.length === list?.length) for (const b of list) kept.add(b.name);
    else kept.clear();
  }

  async function rescan() {
    busy = true;
    failure = null;
    await repo.sync('fetch');
    failure = repo.error;
    await load();
    busy = false;
  }

  async function remove() {
    const picked = selected;
    const unsafe = picked.filter((b) => b.unpushed > 0);
    const names = unsafe.slice(0, NAMES_SHOWN).map((b) => b.name);
    if (unsafe.length > NAMES_SHOWN) names.push(t('clean.confirm.more', { count: unsafe.length - NAMES_SHOWN }));
    const body = unsafe.length
      ? t('clean.confirm.risky', { count: picked.length, names: names.join('\n') })
      : t('clean.confirm.safe', { count: picked.length });
    if (!(await confirmDialog.ask(t('clean.confirm.title'), body, { confirmLabel: t('cf.delete'), danger: true }))) return;
    if (repo.root !== root) return onclose();
    busy = true;
    failure = null;
    if (await repo.deleteBranches(picked.map((b) => b.name))) return onclose();
    failure = repo.error;
    await load();
    busy = false;
  }

  function focus(node: HTMLElement) {
    node.focus();
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="ov" onclick={onclose}>
  <div class="dlg" role="dialog" aria-modal="true" aria-label={t('clean.title')} tabindex="-1" use:focus onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === 'Escape' && onclose()}>
    <div class="head">
      <h3>{t('clean.title')}</h3>
      <p>{repo.remotes.length ? t('clean.intro') : t('clean.noRemote')}</p>
    </div>

    {#if list === null}
      <div class="msg"><Spinner /> {t('clean.loading')}</div>
    {:else if !list.length}
      {#if repo.remotes.length && !failure}<div class="msg">{t('clean.none')}</div>{/if}
    {:else}
      <div class="sum">{t('clean.summary', { total: list.length, gone, never: list.length - gone, risky })}</div>
      <label class="all">
        <input type="checkbox" checked={selected.length === list.length} indeterminate={selected.length > 0 && selected.length < list.length} disabled={busy} onchange={toggleAll} />
        {t('clean.selectAll')}
      </label>
      <ul>
        {#each list as b (b.name)}
          <li>
            <label title="{b.name}&#10;{b.subject}">
              <input type="checkbox" checked={!kept.has(b.name)} disabled={busy} onchange={() => toggle(b.name)} />
              <span class="info">
                <span class="line"><span class="nm">{b.name}</span><span class="tag" class:gone={b.gone}>{b.gone ? t('clean.gone') : t('clean.never')}</span></span>
                <span class="line sub">
                  <span class="mono">{b.oid.slice(0, 7)}</span>
                  <span class="subject">{b.subject}</span>
                  <span>{shortDate(b.time)}</span>
                </span>
                {#if b.unpushed}<span class="line warn">{t(b.unpushed === 1 ? 'clean.unpushed.one' : 'clean.unpushed.many', { count: b.unpushed })}</span>{/if}
              </span>
            </label>
          </li>
        {/each}
      </ul>
    {/if}

    {#if failure}<div class="err" role="alert">{failure}</div>{/if}

    <div class="foot">
      {#if repo.remotes.length}
        <button class="btn" disabled={busy || repo.busy || !!repo.syncing} onclick={rescan}>{#if repo.syncing === 'fetch'}<Spinner /> {t('clean.fetching')}{:else}{t('clean.rescan')}{/if}</button>
      {/if}
      <span class="sp"></span>
      <button class="btn" onclick={onclose}>{t('clean.cancel')}</button>
      {#if list?.length}
        <button class="btn pri del" disabled={busy || repo.busy || !selected.length} onclick={remove}>{t(selected.length === 1 ? 'clean.delete.one' : 'clean.delete.many', { count: selected.length })}</button>
      {/if}
    </div>
  </div>
</div>

<style>
  .ov { position: fixed; inset: 0; z-index: 50; background: var(--scrim); display: flex; align-items: flex-start; justify-content: center; padding-top: 10vh; }
  .dlg { width: 600px; max-width: calc(100vw - 32px); max-height: 80vh; display: flex; flex-direction: column; border: 1px solid var(--line2); border-radius: 16px; background: var(--panel); box-shadow: 0 40px 100px -20px #000; overflow: hidden; }
  .dlg:focus { outline: none; }
  .head { padding: 18px 20px 10px; }
  h3 { font: 600 18px var(--display); letter-spacing: -.01em; margin-bottom: 4px; }
  p { color: var(--dim); }
  .msg { display: flex; align-items: center; gap: 8px; padding: 8px 20px 18px; color: var(--faint); }
  .sum { padding: 0 20px 10px; font-size: 12px; color: var(--dim); }
  label { display: flex; gap: 10px; cursor: pointer; }
  input { accent-color: var(--amber); flex: none; }
  .all { align-items: center; padding: 7px 20px; border-block: 1px solid var(--line); font-size: 12px; font-weight: 500; }
  ul { list-style: none; padding: 4px 0; overflow: auto; min-height: 0; }
  li label { align-items: flex-start; padding: 6px 20px; }
  li label:hover { background: var(--hover); }
  li input { margin-top: 3px; }
  .info { display: flex; flex-direction: column; gap: 2px; min-width: 0; flex: 1; }
  .line { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .nm { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font: 500 12px var(--mono); }
  .tag { flex: none; font: 500 10px var(--mono); padding: 1px 6px; border-radius: 5px; border: 1px solid var(--line3); color: var(--dim); }
  .tag.gone { color: var(--red); border-color: color-mix(in srgb, var(--red) 45%, transparent); }
  .sub { font-size: 11.5px; color: var(--faint); white-space: nowrap; }
  .subject { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .warn { font-size: 11.5px; color: var(--amber); }
  .err { padding: 8px 20px; color: var(--red); font-size: 12px; white-space: pre-wrap; max-height: 90px; overflow: auto; }
  .foot { display: flex; align-items: center; gap: 10px; padding: 12px 20px; border-top: 1px solid var(--line); background: var(--bg2); }
  .sp { flex: 1; }
  .btn.del { background: var(--red); border-color: var(--red); color: var(--on-red); }
</style>
