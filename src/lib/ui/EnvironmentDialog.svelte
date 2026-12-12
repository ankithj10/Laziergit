<script lang="ts">
  import { t } from '../i18n';
  import { ipc } from '../ipc';
  import { environments } from '../stores/environments.svelte';
  import { repo } from '../stores/repo.svelte';
  import Icon from './Icon.svelte';

  const env = $derived(environments.editing);
  const label = (p: string) => p.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || p;
  const nameError = $derived(env ? environments.nameError(env.name, env.id) : null);
  const canSave = $derived(!!env && !nameError && env.repos.length > 0);
  const addable = $derived(repo.recent.filter((r) => !env?.repos.includes(r)));

  function close() {
    environments.editing = null;
  }

  function save() {
    if (env && canSave && environments.save(env)) close();
  }

  function add(path: string) {
    if (env && !env.repos.includes(path)) env.repos.push(path);
  }

  async function pick() {
    const path = await ipc.pickFolder();
    if (path) add(path);
  }

  function move(i: number, step: number) {
    if (!env) return;
    const j = i + step;
    if (j < 0 || j >= env.repos.length) return;
    [env.repos[i], env.repos[j]] = [env.repos[j], env.repos[i]];
  }

  function onkey(e: KeyboardEvent) {
    if (env && e.key === 'Escape') close();
  }
</script>

<svelte:window onkeydown={onkey} />

{#if env}
  <div class="scrim" role="presentation" onclick={close}>
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <div class="dlg" role="dialog" aria-modal="true" aria-label={env.id ? t('env.dialog.edit') : t('env.dialog.new')} tabindex="-1" onclick={(e) => e.stopPropagation()}>
    <form onsubmit={(e) => { e.preventDefault(); save(); }}>
      <h3>{env.id ? t('env.dialog.edit') : t('env.dialog.new')}</h3>
      <label class="fld">
        <span>{t('env.name')}</span>
        <!-- svelte-ignore a11y_autofocus -->
        <input bind:value={env.name} placeholder={t('env.name.placeholder')} autofocus />
      </label>
      {#if nameError === 'taken'}<p class="err" role="alert">{t('env.name.taken')}</p>{/if}

      <div class="fld">
        <span>{t('env.repos')}</span>
        {#if env.repos.length}
          <ul>
            {#each env.repos as r, i (r)}
              <li>
                <span class="nm mono" title={r}>{label(r)}</span>
                <button type="button" class="ic" aria-label={t('env.moveUp', { name: label(r) })} disabled={i === 0} onclick={() => move(i, -1)}><Icon name="up" size={12} /></button>
                <button type="button" class="ic" aria-label={t('env.moveDown', { name: label(r) })} disabled={i === env.repos.length - 1} onclick={() => move(i, 1)}><Icon name="down" size={12} /></button>
                <button type="button" class="ic" aria-label={t('env.remove', { name: label(r) })} onclick={() => env.repos.splice(i, 1)}><Icon name="x" size={12} /></button>
              </li>
            {/each}
          </ul>
        {:else}
          <p class="none">{t('env.noRepos')}</p>
        {/if}
        <div class="add">
          <button type="button" class="btn" onclick={pick}>{t('env.add')}</button>
          {#if addable.length}
            <select aria-label={t('env.addRecent')} onchange={(e) => { add(e.currentTarget.value); e.currentTarget.value = ''; }}>
              <option value="">{t('env.addRecent')}</option>
              {#each addable as r (r)}<option value={r} title={r}>{label(r)}</option>{/each}
            </select>
          {/if}
        </div>
      </div>

      <div class="acts">
        <button type="button" class="btn" onclick={close}>{t('env.cancel')}</button>
        <button type="submit" class="btn pri" disabled={!canSave}>{t('env.save')}</button>
      </div>
    </form>
    </div>
  </div>
{/if}

<style>
  .scrim { position: fixed; inset: 0; z-index: 80; background: rgba(0,0,0,.55); display: grid; place-items: center; }
  .dlg { width: 460px; max-width: calc(100vw - 32px); background: var(--panel); border: 1px solid var(--line2); border-radius: 14px; padding: 22px; }
  form { display: flex; flex-direction: column; gap: 14px; }
  h3 { font: 600 18px var(--display); letter-spacing: -.01em; }
  .fld { display: flex; flex-direction: column; gap: 6px; }
  .fld > span { color: var(--dim); font-size: 12px; }
  input, select { height: 32px; padding: 0 10px; background: var(--bg); border: 1px solid var(--line2); border-radius: 7px; }
  ul { list-style: none; padding: 0; margin: 0; display: flex; flex-direction: column; border: 1px solid var(--line); border-radius: 8px; max-height: 220px; overflow: auto; }
  li { display: flex; align-items: center; gap: 4px; padding: 4px 6px 4px 10px; }
  li + li { border-top: 1px solid var(--line); }
  .nm { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ic { display: grid; place-items: center; width: 24px; height: 24px; border-radius: 6px; color: var(--dim); }
  .ic:hover:not(:disabled) { background: var(--panel2); color: var(--ink); }
  .ic:disabled { opacity: .3; }
  .none { color: var(--dim); }
  .err { color: var(--red); margin-top: -8px; }
  .add { display: flex; gap: 8px; }
  .acts { display: flex; justify-content: flex-end; gap: 10px; }
  .btn:disabled { opacity: .45; }
</style>
