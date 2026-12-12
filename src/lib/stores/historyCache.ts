import type { CommitEntry } from '../ipc';

export interface HistoryPages {
  commits: CommitEntry[];
  done: boolean;
  sig: string;
}

/** Tabs whose loaded commits are kept so switching back paints at once. Older ones reload their first page instead. */
export const HISTORY_CACHE_TABS = 3;

const pages = new Map<string, HistoryPages>();

export const historyCache = {
  get: (root: string) => pages.get(root),
  /** Store a tab's rows as the most recently used, dropping the least recently used beyond the limit. */
  set(root: string, entry: HistoryPages) {
    pages.delete(root);
    pages.set(root, entry);
    while (pages.size > HISTORY_CACHE_TABS) pages.delete(pages.keys().next().value!);
  },
  delete: (root: string) => void pages.delete(root),
  /** Drop every tab's rows except `keep`'s; used when the window is hidden. */
  trim(keep: string | null) {
    for (const k of [...pages.keys()]) if (k !== keep) pages.delete(k);
  },
  get size() {
    return pages.size;
  },
};
