/** A ref name split for middle truncation: the head may be cut with an ellipsis, the tail always stays.
 * `feature/GIT-482-lane-routing-for-octopus-merges` keeps `octopus-merges` visible, so long names that
 * share a prefix stay distinguishable. The tail is whole words (split after `-`, `_`, `.`). */
export interface SplitName {
  /** Folder part, e.g. `feature/` (empty when `dir` is false or there is none). */
  dir: string;
  head: string;
  tail: string;
}

export function splitName(name: string, { dir = true, tail = 13 }: { dir?: boolean; tail?: number } = {}): SplitName {
  const i = name.lastIndexOf('/');
  const d = dir && i >= 0 ? name.slice(0, i + 1) : '';
  const leaf = i >= 0 ? name.slice(i + 1) : name;
  if (leaf.length <= tail + 6) return { dir: d, head: leaf, tail: '' };
  const words = leaf.split(/(?<=[-_.])/);
  let t = '';
  while (words.length > 1 && t.length < tail) t = words.pop() + t;
  return { dir: d, head: words.join(''), tail: t };
}

/** Group names by their folder prefix (`feature/x` → `feature`); names without one go under ''. */
export function groupByFolder<T>(items: T[], name: (t: T) => string): Map<string, T[]> {
  const out = new Map<string, T[]>();
  for (const it of items) {
    const n = name(it);
    const i = n.lastIndexOf('/');
    const k = i < 0 ? '' : n.slice(0, i);
    const list = out.get(k);
    if (list) list.push(it);
    else out.set(k, [it]);
  }
  return out;
}
