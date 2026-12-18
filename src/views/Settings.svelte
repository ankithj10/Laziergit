<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { t } from '../lib/i18n';
  import { THEME_TOKENS, isColor, type ThemeToken } from '../lib/settings/custom';
  import { integrations } from '../lib/stores/integrations.svelte';
    import { findConflict, importLazygitKeys, formatKey, isModifierOnly, type Bindable } from '../lib/keymap/bindings';
  import { fuzzyScore, keyOf, keymap, listAllActions } from '../lib/keymap/actions.svelte';
  import { settings, DEFAULTS, CONTEXT_CHOICES, AUTO_FETCH_CHOICES } from '../lib/settings/settings.svelte';
  import { THEMES, type Theme } from '../lib/settings/theme';
  import { confirmDialog } from '../lib/stores/confirm.svelte';
  import { ipc } from '../lib/ipc';
  import { repo } from '../lib/stores/repo.svelte';
  import { environments } from '../lib/stores/environments.svelte';
  import { update } from '../lib/stores/update.svelte';
  import Icon from '../lib/ui/Icon.svelte';
  import type { IconName } from '../lib/ui/icons';

  let query = $state('');
  let recording = $state<string | null>(null);
  let pending = $state<{ id: string; key: string; other: Bindable } | null>(null);

  const themeKey = { system: 'settings.theme.system', dark: 'settings.theme.dark', light: 'settings.theme.light', carbon: 'settings.theme.carbon', mulberry: 'settings.theme.mulberry', slate: 'settings.theme.slate', 'neutral-modern': 'settings.theme.neutralModern', 'sage-plum': 'settings.theme.sagePlum' } as const satisfies Record<Theme, string>;
  /** Fixed colours for the theme thumbnails, so each shows its own palette whatever theme is active. */
  const THEME_PREVIEW: Record<Theme, { bg: string; side: string; ink: string; faint: string; amber: string }> = {
    system: { bg: 'linear-gradient(90deg, #0e0f11 50%, #f7f7f8 50%)', side: 'linear-gradient(90deg, #131417 50%, #efeff1 50%)', ink: '#888', faint: '#666', amber: '#f5a524' },
    dark: { bg: '#0e0f11', side: '#131417', ink: '#ececee', faint: '#75767f', amber: '#f5a524' },
    light: { bg: '#f7f7f8', side: '#efeff1', ink: '#1c1d21', faint: '#696a74', amber: '#a35a00' },
    carbon: { bg: '#000000', side: '#070707', ink: '#ededee', faint: '#7e7e85', amber: '#f2f2f3' },
    mulberry: { bg: '#130f15', side: '#19141c', ink: '#f0e9f1', faint: '#8d8093', amber: '#f5ac85' },
    slate: { bg: '#1e2228', side: '#21252b', ink: '#dcdfe4', faint: '#949cab', amber: '#61afef' },
    'neutral-modern': { bg: '#181818', side: '#1f1f1f', ink: '#e0e0e0', faint: '#929292', amber: '#4daafc' },
    'sage-plum': { bg: '#ecefe9', side: '#e3e8e0', ink: '#1c231c', faint: '#5b6558', amber: '#8a3d6b' },
  };

  onMount(() => {
    void integrations.loadEditors();
    void integrations.loadAiProviders();
    void integrations.loadCommandsPath();
    if (update.reveal) {
      update.reveal = false;
      goTo('updates');
    }
  });

  /** Colour shown in a picker: the override, else what the active theme currently uses. */
  function tokenHex(token: ThemeToken): string {
    void settings.data.theme;
    const own = settings.data.themeColors[token];
    if (own && /^#[0-9a-f]{6}$/i.test(own)) return own;
    const live = getComputedStyle(document.documentElement).getPropertyValue(`--${token}`).trim();
    return /^#[0-9a-f]{6}$/i.test(live) ? live : '#000000';
  }

  function setToken(token: ThemeToken, value: string) {
    if (isColor(value)) settings.update({ themeColors: { ...settings.data.themeColors, [token]: value } });
  }

  let authorName = $state('');
  let authorColor = $state('#62d394');
  function addAuthor() {
    const k = authorName.trim().toLowerCase();
    if (!k || !isColor(authorColor)) return;
    settings.update({ authorColors: { ...settings.data.authorColors, [k]: authorColor } });
    authorName = '';
  }
  function removeAuthor(k: string) {
    const { [k]: _gone, ...rest } = settings.data.authorColors;
    settings.update({ authorColors: rest });
  }

  let rulePattern = $state('');
  let ruleColor = $state('#4cc4dc');
  function addRule() {
    const pattern = rulePattern.trim();
    if (!pattern || !isColor(ruleColor)) return;
    settings.update({ branchColors: [...settings.data.branchColors, { pattern, color: ruleColor }] });
    rulePattern = '';
  }
  function removeRule(i: number) {
    settings.update({ branchColors: settings.data.branchColors.filter((_, n) => n !== i) });
  }

  // Re-read on every override change so the table reflects edits immediately.
  const rows = $derived.by(() => {
    void keymap.overrides;
    return listAllActions()
      .map((a) => ({ id: a.id, title: a.title, keys: keymap.keysOf(a), changed: keymap.isOverridden(a.id), danger: a.danger }))
      .filter((r) => !query || [r.title, r.id, ...r.keys].some((t) => fuzzyScore(query, t) >= 0))
      .sort((a, b) => a.title.localeCompare(b.title));
  });

  function allBindable(): Bindable[] {
    return listAllActions().map((a) => ({ id: a.id, title: a.title, keys: keymap.keysOf(a), context: a.context }));
  }

  function stop() {
    recording = null;
    keymap.capturing = false;
    window.removeEventListener('keydown', onRecordKey, true);
  }

  function startRecording(id: string) {
    stop();
    pending = null;
    recording = id;
    keymap.capturing = true;
    window.addEventListener('keydown', onRecordKey, true);
  }

  function onRecordKey(e: KeyboardEvent) {
    e.preventDefault();
    e.stopPropagation();
    if (isModifierOnly(e.key)) return;
    const id = recording;
    if (e.key === 'Escape' || !id) return stop();
    const key = keyOf(e);
    stop();
    const other = findConflict(key, id, allBindable());
    if (other) {
      pending = { id, key, other };
      return;
    }
    addKey(id, key);
  }

  function currentKeys(id: string): string[] {
    const a = listAllActions().find((x) => x.id === id);
    return a ? keymap.keysOf(a) : [];
  }

  function addKey(id: string, key: string) {
    keymap.set(id, [...currentKeys(id).filter((k) => k !== key), key]);
  }

  function removeKey(id: string, key: string) {
    keymap.set(id, currentKeys(id).filter((k) => k !== key));
  }

  function reassign() {
    if (!pending) return;
    const { id, key, other } = pending;
    pending = null;
    keymap.set(other.id, other.keys.filter((k) => k !== key));
    addKey(id, key);
  }

  const folderName = (p: string) => p.replace(/[\/]+$/, '').split(/[\/]/).pop() || p;
  async function removeEnvironment(id: string, name: string) {
    if (await confirmDialog.ask(t('env.delete.title'), t('env.delete.body', { name }), { confirmLabel: t('env.deleteConfirm'), danger: true })) environments.remove(id);
  }
  let fileMsg = $state('');
  async function reloadLayers() {
    settings.setLayers(await ipc.configLayers(repo.root));
  }
  async function saveLayer(scope: 'user' | 'repo') {
    // Only what differs from the defaults, taken from the app's own choices rather than from other files' values.
    const values = Object.fromEntries(Object.entries(settings.base).filter(([k, v]) => JSON.stringify(v) !== JSON.stringify(DEFAULTS[k as keyof typeof DEFAULTS])));
    try {
      fileMsg = `Saved ${Object.keys(values).length} setting${Object.keys(values).length === 1 ? '' : 's'} to ${await ipc.saveConfigLayer(scope, repo.root, values)}.`;
      await reloadLayers();
    } catch (e) {
      fileMsg = String((e as { message?: string })?.message ?? e);
    }
  }
  async function removeLayer(scope: 'user' | 'repo') {
    const ok = await confirmDialog.ask('Remove settings file', `Delete the ${scope === 'user' ? 'user' : 'repository'} settings file? Your choices on this screen stay as they are.`, { confirmLabel: 'Remove', danger: true });
    if (!ok) return;
    try {
      await ipc.removeConfigLayer(scope, repo.root);
      fileMsg = 'Removed.';
      await reloadLayers();
    } catch (e) {
      fileMsg = String((e as { message?: string })?.message ?? e);
    }
  }
  let importing = $state(false);
  let importText = $state('');
  let importMsg = $state('');
  function runImport() {
    const { overrides, skipped } = importLazygitKeys(importText, new Set(listAllActions().map((a) => a.id)));
    keymap.merge(overrides);
    const n = Object.keys(overrides).length;
    importMsg = `Imported ${n} action${n === 1 ? '' : 's'}.${skipped.length ? ` Skipped: ${skipped.join(', ')}.` : ''}`;
  }

  async function resetAll() {
    const ok = await confirmDialog.ask(t('cf.resetKeys.title'), t('cf.resetKeys.body'), { confirmLabel: t('cf.resetKeys') });
    if (ok) keymap.resetAll();
  }

  function onWindowKey(e: KeyboardEvent) {
    if (e.key === 'Escape' && !keymap.capturing && !confirmDialog.current && !environments.editing) settings.open = false;
  }

  onDestroy(stop);

  // ---- navigation rail ----
  type NavId = 'appearance' | 'colors' | 'diffs' | 'integrations' | 'envs' | 'files' | 'keys' | 'updates';
  const nav: { id: NavId; label: string; icon: IconName }[] = [
    { id: 'appearance', label: t('settings.appearance'), icon: 'sliders' },
    { id: 'colors', label: t('settings.colors'), icon: 'pencil' },
    { id: 'diffs', label: t('settings.diffs'), icon: 'compare' },
    { id: 'integrations', label: t('settings.integrations'), icon: 'link' },
    { id: 'envs', label: t('env.title'), icon: 'box' },
    { id: 'files', label: 'Config files', icon: 'folder' },
    { id: 'keys', label: t('settings.shortcuts'), icon: 'terminal' },
    { id: 'updates', label: t('update.title'), icon: 'refresh' },
  ];
  let main = $state<HTMLElement>();
  let current = $state<NavId>('appearance');
  const currentLabel = $derived(nav.find((n) => n.id === current)?.label ?? '');
  function goTo(id: NavId) {
    current = id;
    document.getElementById(`s-${id}`)?.scrollIntoView({ block: 'start', behavior: 'smooth' });
  }
  function spy() {
    if (!main) return;
    if (main.scrollTop + main.clientHeight >= main.scrollHeight - 4) return void (current = nav[nav.length - 1].id);
    let cur = nav[0].id;
    for (const n of nav) {
      const el = document.getElementById(`s-${n.id}`);
      if (el && el.getBoundingClientRect().top - main.getBoundingClientRect().top < 120) cur = n.id;
    }
    current = cur;
  }
  /** True when the app's own choice (before any config file) differs from the default. */
  const isMod = (k: keyof typeof DEFAULTS) => JSON.stringify(settings.base[k]) !== JSON.stringify(DEFAULTS[k]);
  const modifiedCount = $derived((Object.keys(DEFAULTS) as (keyof typeof DEFAULTS)[]).filter(isMod).length);
  const keysChanged = $derived(Object.keys(keymap.overrides).length);
  const lockedCount = $derived(Object.keys(settings.layers.values).length);
</script>

<svelte:window onkeydown={onWindowKey} />

{#snippet toggle(on: boolean, set: (v: boolean) => void, disabled = false, label = '')}
  <span class="sw"><input type="checkbox" role="switch" checked={on} {disabled} aria-label={label || undefined} onchange={(e) => set(e.currentTarget.checked)} /><i></i></span>
{/snippet}

<div class="settings">
  <aside class="rail">
    <h2>{t('settings.title')}</h2>
    <nav aria-label={t('settings.title')}>
      {#each nav as n (n.id)}
        <button class="navlink" class:on={current === n.id} aria-current={current === n.id ? 'true' : undefined} onclick={() => goTo(n.id)}>
          <Icon name={n.icon} size={15} />
          <span>{n.label}</span>
          {#if n.id === 'keys' && keysChanged}<span class="pill amb">{keysChanged}</span>{/if}
          {#if n.id === 'files' && lockedCount}<span class="pill">{lockedCount} locked</span>{/if}
        </button>
      {/each}
    </nav>
  </aside>

  <div class="main" bind:this={main} onscroll={spy}>
    <div class="bar">
      <span class="crumb">{t('settings.title')} › <b>{currentLabel}</b></span>
      {#if modifiedCount}<span class="pill amb">{modifiedCount} modified</span>{/if}
      <button class="btn" onclick={() => (settings.open = false)}>{t('settings.close')} <kbd>Esc</kbd></button>
    </div>

    <div class="inner">
      <section id="s-appearance" aria-labelledby="h-appearance">
        <h3 id="h-appearance">{t('settings.appearance')}</h3>
        <div class="card">
          <div class="set stack" class:mod={isMod('theme')}>
            <div class="t" id="theme-lbl">{t('settings.theme')}</div>
            <div class="themes" role="radiogroup" aria-labelledby="theme-lbl">
              {#each THEMES as th}
                {@const c = THEME_PREVIEW[th]}
                <button class="tc" class:on={settings.data.theme === th} role="radio" aria-checked={settings.data.theme === th} onclick={() => settings.update({ theme: th })}>
                  <span class="th" style:background={c.bg}>
                    <i style:background={c.side}></i>
                    <span class="m"><b style:background={c.ink} style:width="70%"></b><b style:background={c.faint} style:width="90%"></b><b style:background={c.amber} style:width="40%"></b></span>
                  </span>
                  <span class="nm">{t(themeKey[th])}<Icon name="check" size={13} /></span>
                </button>
              {/each}
            </div>
          </div>
        </div>
        <div class="card">
          <div class="set" class:mod={isMod('density')}>
            <div class="t" id="dens-lbl">{t('settings.density')}</div>
            <div class="c seg" role="radiogroup" aria-labelledby="dens-lbl">
              {#each ['comfortable', 'compact'] as const as l}
                <button role="radio" aria-checked={settings.data.density === l} class:on={settings.data.density === l} onclick={() => settings.update({ density: l })}>{t(`settings.density.${l}`)}</button>
              {/each}
            </div>
          </div>
          <label class="set" class:mod={isMod('showCommandLog')}>
            <span class="t">{t('settings.commandLog')}</span>
            <span class="c">{@render toggle(settings.data.showCommandLog, (v) => settings.update({ showCommandLog: v }))}</span>
          </label>
        </div>
      </section>

      <section id="s-colors" aria-labelledby="h-colors">
        <h3 id="h-colors">{t('settings.colors')}</h3>
        <div class="card">
          <div class="set stack">
            <p class="d">{t('settings.colors.note')}</p>
            <div class="swatches">
              {#each THEME_TOKENS as tok (tok)}
                <label class="swc">
                  <input type="color" value={tokenHex(tok)} oninput={(e) => setToken(tok, e.currentTarget.value)} aria-label={tok} />
                  <span class="mono">{tok}</span>
                </label>
              {/each}
            </div>
            <div><button class="btn" disabled={Object.keys(settings.data.themeColors).length === 0} onclick={() => settings.update({ themeColors: {} })}>{t('settings.colors.reset')}</button></div>
          </div>
        </div>

        <h3 class="sub" id="s-authors">{t('settings.authors')}</h3>
        <div class="card">
          <div class="set stack">
            <p class="d">{t('settings.authors.note')}</p>
            {#if Object.keys(settings.data.authorColors).length}
              <ul class="rows">
                {#each Object.entries(settings.data.authorColors) as [k, c] (k)}
                  <li><span class="dot" style:background={c}></span><span class="grow mono">{k}</span><button class="rst" onclick={() => removeAuthor(k)}>{t('settings.remove')}</button></li>
                {/each}
              </ul>
            {/if}
            <form class="add-row" onsubmit={(e) => { e.preventDefault(); addAuthor(); }}>
              <input bind:value={authorName} placeholder={t('settings.authors.placeholder')} aria-label={t('settings.authors.placeholder')} />
              <input type="color" class="cp" bind:value={authorColor} aria-label={t('settings.authors')} />
              <button class="btn" type="submit" disabled={!authorName.trim()}><Icon name="plus" size={13} /> {t('settings.authors.add')}</button>
            </form>
          </div>
        </div>

        <h3 class="sub" id="s-branches">{t('settings.branches')}</h3>
        <div class="card">
          <div class="set stack">
            <p class="d">{t('settings.branches.note')}</p>
            {#if settings.data.branchColors.length}
              <ul class="rows">
                {#each settings.data.branchColors as r, i (r.pattern + i)}
                  <li><span class="dot" style:background={r.color}></span><span class="grow mono">{r.pattern}</span><button class="rst" onclick={() => removeRule(i)}>{t('settings.remove')}</button></li>
                {/each}
              </ul>
            {/if}
            <form class="add-row" onsubmit={(e) => { e.preventDefault(); addRule(); }}>
              <input bind:value={rulePattern} placeholder={t('settings.branches.placeholder')} aria-label={t('settings.branches.placeholder')} />
              <input type="color" class="cp" bind:value={ruleColor} aria-label={t('settings.branches')} />
              <button class="btn" type="submit" disabled={!rulePattern.trim()}><Icon name="plus" size={13} /> {t('settings.branches.add')}</button>
            </form>
          </div>
        </div>
      </section>

      <section id="s-diffs" aria-labelledby="h-diffs">
        <h3 id="h-diffs">{t('settings.diffs')}</h3>
        <div class="card">
          <div class="set" class:mod={isMod('diffMode')}>
            <div class="t" id="dm-lbl">{t('settings.diffMode')}</div>
            <div class="c seg" role="radiogroup" aria-labelledby="dm-lbl">
              {#each ['unified', 'split', 'inline'] as const as m}
                <button role="radio" aria-checked={settings.data.diffMode === m} class:on={settings.data.diffMode === m} onclick={() => settings.update({ diffMode: m })}>{t(`settings.diffMode.${m}`)}</button>
              {/each}
            </div>
          </div>
          <label class="set" class:mod={isMod('diffContext')}>
            <span class="t">{t('settings.diffContext')}</span>
            <select class="c" value={settings.data.diffContext} onchange={(e) => settings.update({ diffContext: Number(e.currentTarget.value) })}>
              {#each CONTEXT_CHOICES as n}<option value={n}>{n}</option>{/each}
            </select>
          </label>
          <label class="set" class:mod={isMod('wordDiff')}>
            <span class="t">{t('settings.wordDiff')}</span>
            <span class="c">{@render toggle(settings.data.wordDiff, (v) => settings.update({ wordDiff: v }))}</span>
          </label>
          <label class="set" class:mod={isMod('syntaxHighlight')}>
            <span class="t">{t('settings.syntaxHighlight')}</span>
            <span class="c">{@render toggle(settings.data.syntaxHighlight, (v) => settings.update({ syntaxHighlight: v }))}</span>
          </label>
          <label class="set" class:mod={isMod('diffIgnoreWhitespace')}>
            <span class="t">{t('settings.diffWhitespace')}</span>
            <span class="c">{@render toggle(settings.data.diffIgnoreWhitespace, (v) => settings.update({ diffIgnoreWhitespace: v }))}</span>
          </label>
        </div>
        <p class="note">{t('settings.diffNote')}</p>
      </section>

      <section id="s-integrations" aria-labelledby="h-integrations">
        <h3 id="h-integrations">{t('settings.integrations')}</h3>
        <div class="card">
          <label class="set" class:mod={isMod('editor')}>
            <span><span class="t">{t('settings.editor')}</span><span class="d">{t('settings.editor.note')}</span></span>
            <select class="c" value={settings.data.editor} onchange={(e) => settings.update({ editor: e.currentTarget.value })}>
              {#each integrations.editors as ed (ed.id)}
                <option value={ed.id}>{ed.label}{ed.available ? '' : ` (${t('settings.editor.notFound')})`}</option>
              {:else}
                <option value={settings.data.editor}>{settings.data.editor}</option>
              {/each}
            </select>
          </label>
          <label class="set" class:mod={isMod('showPrState')}>
            <span><span class="t">{t('settings.prState')}</span><span class="d">{t('settings.prState.note')}</span></span>
            <span class="c">{@render toggle(settings.data.showPrState, (v) => settings.update({ showPrState: v }))}</span>
          </label>
          <label class="set" class:mod={isMod('prAutoRefresh')}>
            <span><span class="t">{t('settings.prAutoRefresh')}</span><span class="d">{t('settings.prAutoRefresh.note')}</span></span>
            <span class="c">{@render toggle(settings.data.prAutoRefresh, (v) => settings.update({ prAutoRefresh: v }), !settings.data.showPrState)}</span>
          </label>
          <label class="set" class:mod={isMod('prImages')}>
            <span><span class="t">{t('settings.prImages')}</span><span class="d">{t('settings.prImages.note')}</span></span>
            <span class="c">{@render toggle(settings.data.prImages, (v) => settings.update({ prImages: v }), !settings.data.showPrState)}</span>
          </label>
          <label class="set" class:mod={isMod('aiCommit')}>
            <span><span class="t">{t('settings.ai')}<span class="pill amb exp">{t('settings.experimental')}</span>{#if settings.locked('aiCommit')}<span class="pill">set by file</span>{/if}</span><span class="d">{t('settings.ai.note')}</span></span>
            <span class="c">{@render toggle(settings.data.aiCommit, (v) => settings.update({ aiCommit: v }), settings.locked('aiCommit'))}</span>
          </label>
          <label class="set" class:mod={isMod('aiProvider')}>
            <span><span class="t">{t('settings.aiProvider')}{#if settings.locked('aiProvider')}<span class="pill">set by file</span>{/if}</span><span class="d">{t('settings.aiProvider.note')}</span></span>
            <select class="c" value={settings.data.aiProvider} disabled={!settings.data.aiCommit || settings.locked('aiProvider')} onchange={(e) => settings.update({ aiProvider: e.currentTarget.value })}>
              {#each integrations.aiProviders as p (p.id)}
                <option value={p.id}>{p.label}{p.available ? '' : ` (${t('settings.editor.notFound')})`}</option>
              {:else}
                <option value={settings.data.aiProvider}>{settings.data.aiProvider}</option>
              {/each}
            </select>
          </label>
          <label class="set" class:mod={isMod('autoFetch')}>
            <span><span class="t">{t('settings.autoFetch')}{#if settings.locked('autoFetch')}<span class="pill">set by file</span>{/if}</span><span class="d">{t('settings.autoFetch.note')}</span></span>
            <span class="c">{@render toggle(settings.data.autoFetch, (v) => settings.update({ autoFetch: v }), settings.locked('autoFetch'))}</span>
          </label>
          <label class="set" class:mod={isMod('autoFetchAllTabs')}>
            <span><span class="t">{t('settings.autoFetchAllTabs')}{#if settings.locked('autoFetchAllTabs')}<span class="pill">set by file</span>{/if}</span><span class="d">{t('settings.autoFetchAllTabs.note')}</span></span>
            <span class="c">{@render toggle(settings.data.autoFetchAllTabs, (v) => settings.update({ autoFetchAllTabs: v }), !settings.data.autoFetch || settings.locked('autoFetchAllTabs'))}</span>
          </label>
          <label class="set" class:mod={isMod('autoFetchInterval')}>
            <span class="t">{t('settings.autoFetchInterval')}{#if settings.locked('autoFetchInterval')}<span class="pill">set by file</span>{/if}</span>
            <select class="c" value={settings.data.autoFetchInterval} disabled={!settings.data.autoFetch || settings.locked('autoFetchInterval')} onchange={(e) => settings.update({ autoFetchInterval: Number(e.currentTarget.value) })}>
              {#each AUTO_FETCH_CHOICES as n}<option value={n}>{n < 3600 ? `${n / 60} min` : `${n / 3600} h`}</option>{/each}
            </select>
          </label>
        </div>
        <h3 class="sub">{t('settings.commands')}</h3>
        <div class="card">
          <div class="set stack">
            <p class="d">{t('settings.commands.where', { path: integrations.commandsPath || '…' })}</p>
            {#if integrations.commands.disabled_by_policy}
              <div class="warn" role="status"><span>{t('cmd.policyOff')}</span></div>
            {/if}
            {#if integrations.commands.errors.length}
              <div class="warn" role="alert"><span>{t('cmd.errors')}:<br />{integrations.commands.errors.join('\n')}</span></div>
            {/if}
          </div>
        </div>
      </section>

      <section id="s-envs" aria-labelledby="h-envs">
        <h3 id="h-envs">{t('env.title')}</h3>
        <div class="card">
          <div class="set stack">
            <p class="d">{t('settings.environments.note')}</p>
            <ul class="rows">
              {#each environments.list as e (e.id)}
                <li>
                  <span class="grow"><b>{e.name}</b> <span class="n" title={e.repos.join(', ')}>{e.repos.map(folderName).join(', ')}</span></span>
                  <button class="rst" aria-label={t('env.edit', { name: e.name })} onclick={() => environments.startEdit(e.id)}>{t('settings.edit')}</button>
                  <button class="rst" aria-label={t('env.delete', { name: e.name })} onclick={() => removeEnvironment(e.id, e.name)}>{t('settings.remove')}</button>
                </li>
              {:else}
                <li class="empty">{t('settings.environments.none')}</li>
              {/each}
            </ul>
            <div class="tools">
              <button class="btn" onclick={() => environments.startNew()}><Icon name="plus" size={13} /> {t('env.new')}</button>
              <button class="btn" disabled={repo.tabs.length === 0} onclick={() => environments.startNew(repo.tabs)}>{t('env.saveTabs')}</button>
            </div>
          </div>
        </div>
      </section>

      <section id="s-files" aria-labelledby="h-files">
        <h3 id="h-files">Config files</h3>
        <div class="card">
          <div class="set stack">
            {#if settings.layers.sources.length}
              <p class="d">Settings from these files (lowest precedence first) override the choices on this screen:</p>
              <ul class="srcs">{#each settings.layers.sources as f}<li class="mono">{f}</li>{/each}</ul>
              <p class="d">Set by files: {Object.keys(settings.layers.values).join(', ') || 'none'}.</p>
            {/if}
            {#each settings.layers.errors as e}<p class="d err" role="alert">{e}</p>{/each}
            <p class="d">Save your current choices as a settings file, or remove one. Keys a file sets are locked here until the file is removed.</p>
            <div class="tools">
              <button class="btn" onclick={() => saveLayer('user')}>Save to my user file</button>
              <button class="btn" disabled={!repo.root} onclick={() => saveLayer('repo')}>Save for this repository</button>
              <button class="btn" onclick={() => removeLayer('user')}>Remove user file</button>
              <button class="btn" disabled={!repo.root} onclick={() => removeLayer('repo')}>Remove repository file</button>
            </div>
            {#if fileMsg}<p class="d" role="status">{fileMsg}</p>{/if}
          </div>
        </div>
      </section>

      <section id="s-keys" aria-labelledby="h-keys">
        <h3 id="h-keys">{t('settings.shortcuts')}</h3>
        <div class="card">
          <div class="set stack">
            <p class="d">{t('settings.shortcuts.note')}</p>
            <div class="tools">
              <input bind:value={query} placeholder={t('settings.shortcuts.filter')} aria-label={t('settings.shortcuts.filter')} />
              <button class="btn" onclick={() => (importing = !importing)}>Import lazygit keys</button>
              <button class="btn" onclick={resetAll} disabled={Object.keys(keymap.overrides).length === 0}>{t('settings.shortcuts.resetAll')}</button>
            </div>
            {#if importing}
              <div class="import">
                <p class="d">Paste JSON mapping our action ids to lazygit keys, e.g. <code>{'{"undo": "<c-z>", "redo": ["Z", "<c-y>"]}'}</code>. Use <code>&lt;disabled&gt;</code> to turn an action off.</p>
                <textarea rows="5" bind:value={importText} aria-label="Lazygit keys JSON"></textarea>
                <button class="btn" onclick={runImport} disabled={!importText.trim()}>Import</button>
                {#if importMsg}<span role="status">{importMsg}</span>{/if}
              </div>
            {/if}

            {#if pending}
              <div class="warn" role="alert">
                <span><kbd>{formatKey(pending.key)}</kbd> is already used by “{pending.other.title}”.</span>
                <button class="btn" onclick={reassign}>Reassign</button>
                <button class="btn ghost" onclick={() => (pending = null)}>Cancel</button>
              </div>
            {/if}

            <ul class="keys">
              {#each rows as r (r.id)}
                <li class:changed={r.changed}>
                  <span class="kt" class:danger={r.danger}><b>{r.title}</b><small class="mono">{r.id}</small></span>
                  <span class="chipsk">
                    {#each r.keys as k (k)}
                      <span class="kchip"><kbd>{formatKey(k)}</kbd><button aria-label="Remove {formatKey(k)} from {r.title}" onclick={() => removeKey(r.id, k)}>✕</button></span>
                    {:else}
                      <span class="none">disabled</span>
                    {/each}
                    {#if recording === r.id}
                      <span class="rec" role="status">Press a key… (Esc cancels)</span>
                    {:else}
                      <button class="add" aria-label="Add a shortcut to {r.title}" onclick={() => startRecording(r.id)}>+ key</button>
                    {/if}
                  </span>
                  <button class="rst" disabled={!r.changed} aria-label="Reset {r.title} to default" onclick={() => keymap.reset(r.id)}>Reset</button>
                </li>
              {:else}
                <li class="empty">No matching action</li>
              {/each}
            </ul>
          </div>
        </div>
      </section>

      <section id="s-updates" aria-labelledby="h-updates">
        <h3 id="h-updates">{t('update.title')}</h3>
        <div class="card">
          <div class="set stack">
            <div class="t">{t('update.version', { version: __APP_VERSION__ })}</div>
            <p class="d">{t('update.note')}</p>
            {#if update.info}
              <p class="d" role="status">
                {update.info.available ? t('update.available', { version: update.info.latest }) : t('update.current')}
                {#if update.info.available && !update.info.can_install}{t('update.manual')}{/if}
              </p>
            {/if}
            {#if update.installing}<p class="d" role="status">{t('update.installing')}</p>{/if}
            {#if update.error}<p class="d err" role="alert">{update.error}</p>{/if}
            <div class="tools">
              <button class="btn" disabled={update.checking || update.installing} onclick={() => update.check()}>{update.checking ? t('update.checking') : t('update.action')}</button>
              {#if update.info?.available && update.info.can_install}
                <button class="btn pri" disabled={update.installing || repo.busy || !!repo.syncing} title={repo.busy || repo.syncing ? t('update.busy') : undefined} onclick={() => update.install()}>{t('update.install', { version: update.info.latest })}</button>
              {/if}
              <button class="btn ghost" onclick={() => update.openReleases()}>{t('update.notes')}</button>
            </div>
          </div>
        </div>
      </section>
    </div>
  </div>
</div>

<style>
  .settings { flex: 1; display: flex; gap: 10px; min-height: 0; background: var(--bg); }

  /* Left rail */
  .rail { width: 230px; flex: none; display: flex; flex-direction: column; gap: 14px; padding: 18px 12px; border: 1px solid var(--line2); border-radius: 10px; background: var(--panel); overflow: auto; }
  .rail h2 { font: 600 18px var(--display); letter-spacing: -.015em; padding: 0 8px; }
  nav { display: flex; flex-direction: column; gap: 2px; }
  .navlink { position: relative; display: flex; align-items: center; gap: 10px; padding: 7px 10px; border-radius: 8px; color: var(--dim); text-align: left; }
  .navlink:hover { background: var(--hover); color: var(--ink); }
  .navlink.on { background: var(--sel); color: var(--ink); }
  .navlink.on::before { content: ''; position: absolute; left: -9px; top: 7px; bottom: 7px; width: 3px; border-radius: 0 3px 3px 0; background: var(--amber); }
  .navlink .pill { margin-left: auto; }
  .pill { font: 600 10px var(--mono); padding: 2px 7px; border-radius: 99px; border: 1px solid var(--line2); color: var(--faint); white-space: nowrap; }
  .pill.exp { margin-left: 8px; vertical-align: 1px; }
  .pill.amb { color: var(--amber); border-color: var(--amber-line); background: var(--amber-soft); }

  /* Right pane */
  .main { flex: 1; min-width: 0; overflow: auto; }
  .bar { position: sticky; top: 0; z-index: 5; display: flex; align-items: center; gap: 12px; padding: 12px 32px; background: color-mix(in srgb, var(--bg) 88%, transparent); backdrop-filter: blur(8px); border-bottom: 1px solid var(--line); }
  .crumb { flex: 1; color: var(--faint); }
  .crumb b { color: var(--ink); font-weight: 600; }
  .bar .btn kbd { margin-left: 2px; }
  .inner { max-width: 780px; padding: 6px 32px 80px; display: flex; flex-direction: column; }
  section { padding-top: 26px; scroll-margin-top: 48px; }
  section > h3 { font: 600 19px var(--display); letter-spacing: -.01em; margin-bottom: 10px; }
  section > h3.sub { font: 600 10px var(--mono); letter-spacing: .14em; text-transform: uppercase; color: var(--faint); margin: 20px 0 8px; }
  .card { background: var(--bg2); border: 1px solid var(--line); border-radius: 12px; padding: 2px 18px; }
  .card + .card { margin-top: 12px; }

  /* A setting: title and help on the left, control on the right. */
  .set { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 20px; align-items: center; min-height: 48px; padding: 12px 0; border-bottom: 1px solid var(--line); margin: 0; }
  .set:last-child { border-bottom: 0; }
  label.set { cursor: pointer; }
  .set.stack { grid-template-columns: minmax(0, 1fr); gap: 10px; align-items: stretch; }
  .t { display: flex; align-items: center; gap: 8px; font-weight: 500; color: var(--ink); }
  .set.mod > .t::after, .set.mod > span > .t::after { content: ''; width: 6px; height: 6px; border-radius: 50%; background: var(--amber); }
  .d { display: block; color: var(--faint); font-size: 12.5px; line-height: 1.5; margin: 2px 0 0; max-width: 60ch; }
  .d.err { color: var(--red); }
  .d code { font: 11px var(--mono); color: var(--dim); }
  .c { display: flex; align-items: center; justify-self: end; gap: 8px; }
  .note { color: var(--faint); font-size: 12px; margin-top: 8px; line-height: 1.5; }

  /* Controls */
  .seg { display: inline-flex; padding: 2px; background: var(--bg); border: 1px solid var(--line2); border-radius: 9px; }
  .seg button { padding: 4px 12px; border-radius: 7px; color: var(--dim); }
  .seg button:hover { color: var(--ink); }
  .seg button.on { background: var(--raise); color: var(--ink); box-shadow: 0 0 0 1px var(--line3); }
  select { height: 30px; min-width: 170px; max-width: 100%; background: var(--bg); color: var(--ink); border: 1px solid var(--line2); border-radius: 8px; padding: 0 8px; outline: 0; }
  select:focus { border-color: var(--amber-line); box-shadow: 0 0 0 3px var(--amber-soft); }
  select:disabled { opacity: .45; }
  .sw { position: relative; display: inline-block; width: 36px; height: 20px; flex: none; }
  .sw input { position: absolute; inset: 0; width: 100%; height: 100%; opacity: 0; margin: 0; cursor: pointer; z-index: 1; }
  .sw i { position: absolute; inset: 0; border-radius: 99px; background: var(--line3); transition: background .15s; }
  .sw i::after { content: ''; position: absolute; top: 2px; left: 2px; width: 16px; height: 16px; border-radius: 50%; background: #fff; box-shadow: 0 1px 3px rgba(0, 0, 0, .4); transition: transform .15s; }
  .sw input:checked + i { background: var(--amber); }
  .sw input:checked + i::after { transform: translateX(16px); background: var(--knob-on); }
  .sw input:focus-visible + i { box-shadow: 0 0 0 3px var(--amber-soft); }
  .sw input:disabled { cursor: default; }
  .sw input:disabled + i { opacity: .4; }

  /* Theme cards */
  .themes { display: grid; grid-template-columns: repeat(auto-fill, minmax(140px, 1fr)); gap: 10px; }
  .tc { text-align: left; border: 1px solid var(--line2); border-radius: 10px; padding: 8px; background: var(--bg); }
  .tc:hover { border-color: var(--line3); }
  .tc.on { border-color: var(--amber); box-shadow: 0 0 0 3px var(--amber-soft); }
  .th { display: grid; grid-template-columns: 28% 1fr; height: 54px; border-radius: 6px; overflow: hidden; border: 1px solid rgba(128, 128, 128, .25); }
  .th i { display: block; }
  .th .m { display: flex; flex-direction: column; gap: 5px; padding: 7px 8px; }
  .th b { display: block; height: 5px; border-radius: 3px; }
  .nm { display: flex; align-items: center; justify-content: space-between; margin-top: 7px; font-weight: 500; }
  .nm :global(.ic) { color: var(--amber); opacity: 0; }
  .tc.on .nm :global(.ic) { opacity: 1; }

  /* Colors and lists */
  .swatches { display: grid; grid-template-columns: repeat(auto-fill, minmax(118px, 1fr)); gap: 8px; }
  .swc { display: flex; align-items: center; gap: 8px; padding: 5px 8px 5px 5px; border: 1px solid var(--line2); border-radius: 9px; background: var(--bg); color: var(--dim); font-size: 11px; cursor: pointer; }
  /* The native colour input draws its own inner rectangle; strip it so the swatch is one rounded square. */
  input[type='color'] { appearance: none; -webkit-appearance: none; width: 24px; height: 24px; padding: 0; border: 1px solid var(--line3); border-radius: 6px; background: none; cursor: pointer; flex: none; overflow: hidden; }
  input[type='color']::-webkit-color-swatch-wrapper { padding: 0; }
  input[type='color']::-webkit-color-swatch { border: 0; border-radius: 0; }
  input[type='color']::-moz-color-swatch { border: 0; border-radius: 0; }
  .cp { width: 34px; height: 30px; border-radius: 8px; }
  .rows { list-style: none; padding: 0; margin: 0; }
  .rows li { display: flex; align-items: center; gap: 10px; padding: 7px 0; border-bottom: 1px solid var(--line); }
  .rows li:last-child { border-bottom: 0; }
  .n { color: var(--faint); margin-left: 6px; }
  .grow { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .dot { width: 12px; height: 12px; border-radius: 50%; border: 1px solid var(--line2); flex: none; }
  .add-row { display: flex; gap: 8px; align-items: center; }
  .add-row input:not([type='color']), .tools input, textarea { flex: 1; min-width: 0; height: 30px; background: var(--bg); border: 1px solid var(--line2); border-radius: 8px; padding: 0 10px; outline: 0; }
  textarea { height: auto; padding: 8px 10px; width: 100%; font: 12px var(--mono); resize: vertical; }
  .add-row input:focus, .tools input:focus, textarea:focus { border-color: var(--amber-line); box-shadow: 0 0 0 3px var(--amber-soft); }
  .tools { display: flex; flex-wrap: wrap; gap: 8px; }
  .srcs { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; }
  .srcs li { padding: 6px 10px; border: 1px solid var(--line); border-radius: 8px; background: var(--bg); color: var(--dim); font-size: 11.5px; }
  .warn { display: flex; align-items: center; gap: 10px; padding: 8px 12px; border: 1px solid var(--amber-line); border-radius: 8px; background: var(--amber-soft); }
  .warn span { flex: 1; white-space: pre-line; }
  .import { display: grid; gap: 8px; justify-items: start; }

  /* Shortcuts */
  .keys { list-style: none; padding: 0; margin: 0; }
  .keys li { display: grid; grid-template-columns: minmax(0, 1fr) auto auto; align-items: center; gap: 12px; padding: 8px 0; border-bottom: 1px solid var(--line); }
  .keys li:last-child { border-bottom: 0; }
  .keys li.changed .kt b::before { content: '●'; color: var(--amber); margin-right: 6px; font-size: 8px; vertical-align: middle; }
  .kt { display: flex; flex-direction: column; min-width: 0; }
  .kt b { font-weight: 500; }
  .kt.danger { color: var(--red); }
  .kt small { color: var(--faint); }
  .chipsk { display: flex; flex-wrap: wrap; gap: 6px; justify-content: flex-end; align-items: center; }
  .kchip { display: inline-flex; align-items: center; gap: 2px; }
  .kchip button { color: var(--faint); padding: 0 4px; font-size: 10px; }
  .kchip button:hover { color: var(--red); }
  .none { color: var(--faint); font-style: italic; }
  .add, .rst { font: 600 10px var(--mono); color: var(--dim); border: 1px solid var(--line2); border-radius: 6px; padding: 2px 8px; }
  .add { border-style: dashed; }
  .add:hover, .rst:hover:not(:disabled) { color: var(--ink); border-color: var(--ink); }
  .rst:disabled { opacity: .3; cursor: default; }
  .rec { color: var(--amber); font-weight: 600; }
  .empty { display: block !important; color: var(--faint); font-style: italic; }

  /* Narrow window: the rail becomes a strip of tabs above the content. */
  @container app (max-width: 760px) {
    .settings { flex-direction: column; }
    .rail { width: auto; flex-direction: row; align-items: center; padding: 8px 12px; }
    .rail h2 { display: none; }
    nav { flex-direction: row; }
    .navlink { white-space: nowrap; }
    .navlink.on::before, .navlink .pill { display: none; }
    .bar, .inner { padding-left: 16px; padding-right: 16px; }
    .set { grid-template-columns: minmax(0, 1fr); gap: 8px; }
    .c { justify-self: start; }
  }
</style>
