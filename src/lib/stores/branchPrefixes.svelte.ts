const KEY = 'lazier.branchPrefixes';

/** Turn user input into a folder prefix (`bugfix` → `bugfix/`), or null if it can't be one. */
export function normalizePrefix(raw: string): string | null {
  const p = raw.trim().replace(/\/+$/, '');
  if (!p || /[\s~^:?*[\\]|\.\.|^[./-]|\.lock$|@\{/.test(p)) return null;
  return p + '/';
}

function load(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? '[]');
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string' && normalizePrefix(x) === x) : [];
  } catch {
    return [];
  }
}

/** User-defined branch-name prefixes; always offered in the New branch dialog, even if no branch uses them yet. */
class BranchPrefixes {
  list = $state<string[]>(typeof localStorage === 'undefined' ? [] : load());

  add(raw: string): boolean {
    const p = normalizePrefix(raw);
    if (!p) return false;
    if (!this.list.includes(p)) {
      this.list = [...this.list, p];
      this.persist();
    }
    return true;
  }

  remove(p: string) {
    this.list = this.list.filter((x) => x !== p);
    this.persist();
  }

  private persist() {
    try {
      localStorage.setItem(KEY, JSON.stringify(this.list));
    } catch {}
  }
}

export const branchPrefixes = new BranchPrefixes();
