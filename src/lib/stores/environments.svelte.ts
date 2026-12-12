// Named groups of repositories that open together as tabs.
export interface Environment {
  id: string;
  name: string;
  repos: string[];
}

const KEY = 'lazier-git.environments';

/** Keep only well-formed environments; repo paths are trimmed and de-duplicated. */
export function parseEnvironments(raw: string | null): Environment[] {
  try {
    const v = JSON.parse(raw ?? '[]');
    if (!Array.isArray(v)) return [];
    const out: Environment[] = [];
    for (const e of v) {
      if (!e || typeof e.id !== 'string' || typeof e.name !== 'string' || !Array.isArray(e.repos)) continue;
      const repos: string[] = [...new Set<string>((e.repos as unknown[]).filter((r): r is string => typeof r === 'string' && r.trim() !== '').map((r) => r.trim()))];
      if (e.name.trim() && repos.length) out.push({ id: e.id, name: e.name.trim(), repos });
    }
    return out;
  } catch {
    return [];
  }
}

function load(): Environment[] {
  try {
    return parseEnvironments(localStorage.getItem(KEY));
  } catch {
    return [];
  }
}

class EnvironmentStore {
  list = $state<Environment[]>(load());
  /** The environment being created or edited in the dialog; `id` is empty for a new one. */
  editing = $state<Environment | null>(null);

  private persist() {
    try {
      localStorage.setItem(KEY, JSON.stringify(this.list));
    } catch {
      /* storage unavailable: environments last for this session only */
    }
  }

  /** Why `name` cannot be used, or null. `id` is the environment being edited, if any. */
  nameError(name: string, id = ''): 'empty' | 'taken' | null {
    const n = name.trim().toLowerCase();
    if (!n) return 'empty';
    return this.list.some((e) => e.id !== id && e.name.toLowerCase() === n) ? 'taken' : null;
  }

  /** Create or replace an environment; returns false when the name or repo list is invalid. */
  save(env: Environment): boolean {
    const name = env.name.trim();
    const repos = [...new Set(env.repos.map((r) => r.trim()).filter(Boolean))];
    if (this.nameError(name, env.id) || !repos.length) return false;
    const next = { id: env.id || crypto.randomUUID(), name, repos };
    this.list = this.list.some((e) => e.id === next.id) ? this.list.map((e) => (e.id === next.id ? next : e)) : [...this.list, next];
    this.persist();
    return true;
  }

  remove(id: string) {
    this.list = this.list.filter((e) => e.id !== id);
    this.persist();
  }

  startNew(repos: string[] = []) {
    this.editing = { id: '', name: '', repos: [...repos] };
  }

  startEdit(id: string) {
    const e = this.list.find((x) => x.id === id);
    if (e) this.editing = { ...e, repos: [...e.repos] };
  }
}

export const environments = new EnvironmentStore();
