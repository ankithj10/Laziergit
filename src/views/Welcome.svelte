<script lang="ts">
  import { t } from '../lib/i18n';
  import { environments } from '../lib/stores/environments.svelte';
  import { repo } from '../lib/stores/repo.svelte';
  import Icon from '../lib/ui/Icon.svelte';

  const folderName = (p: string) => p.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || p;
</script>

<div class="welcome">
  <div class="col">
    <button class="btn pri open-btn" onclick={() => repo.pickAndOpen()}>
      <Icon name="folderOpen" size={15} /> Open a repository…
      <kbd>Ctrl O</kbd>
    </button>
    {#if repo.error}<p class="err" role="alert">{repo.error}</p>{/if}

    {#if environments.list.length}
      <section aria-labelledby="w-envs">
        <h2 id="w-envs">{t('env.title')}</h2>
        <ul class="card">
          {#each environments.list as e (e.id)}
            <li>
              <button class="item" title={e.repos.map(folderName).join(', ')} aria-label={t('env.open', { name: e.name })} onclick={() => repo.openAll(e.repos)}>
                <Icon name="box" size={15} />
                <span class="nm">{e.name}</span>
                <span class="meta">{t(e.repos.length === 1 ? 'env.count.one' : 'env.count.many', { n: e.repos.length })}</span>
              </button>
            </li>
          {/each}
        </ul>
      </section>
    {/if}

    {#if repo.recent.length}
      <section aria-labelledby="w-recent">
        <h2 id="w-recent">{t('top.recent')}</h2>
        <ul class="card">
          {#each repo.recent as r}
            <li>
              <button class="item" title={r} onclick={() => repo.open(r)}>
                <Icon name="folder" size={15} />
                <span class="nm">{folderName(r)}</span>
              </button>
            </li>
          {/each}
        </ul>
      </section>
    {/if}
  </div>
</div>

<style>
  .welcome { flex: 1; min-height: 0; overflow: auto; display: flex; padding: 32px 16px; }
  .col { margin: auto; width: 100%; max-width: 440px; display: flex; flex-direction: column; gap: 26px; }
  .open-btn { height: 42px; justify-content: center; gap: 10px; font-size: 14px; border-radius: 10px; }
  .open-btn kbd { margin-left: 4px; color: inherit; background: none; border-color: rgba(0,0,0,.25); opacity: .75; }
  .err { color: var(--red); text-align: center; margin-top: -14px; }
  section { display: flex; flex-direction: column; gap: 8px; }
  h2 { font: 600 10px var(--mono); letter-spacing: .14em; text-transform: uppercase; color: var(--faint); padding: 0 4px; }
  .card { list-style: none; margin: 0; padding: 0; border: 1px solid var(--line); border-radius: 12px; background: var(--bg2); overflow: hidden; }
  .card li + li { border-top: 1px solid var(--line); }
  .item { display: flex; align-items: center; gap: 12px; width: 100%; min-height: 44px; padding: 8px 14px; text-align: left; color: var(--ink); }
  .item:hover, .item:focus-visible { background: var(--hover); outline: 0; }
  .item :global(svg) { color: var(--dim); flex: none; }
  .item:hover :global(svg) { color: var(--amber); }
  .nm { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 500; }
  .meta { color: var(--faint); font-size: 12px; flex: none; }
</style>
