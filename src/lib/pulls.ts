// Pure helpers for the pull request inbox: which requests a filter shows and how they are grouped.
import type { PullRequest } from './ipc/bindings/PullRequest';

export type PrFilter = 'all' | 'review' | 'assigned' | 'mine' | 'mentioned';

/** A request together with the repository tab it was listed from. */
export type PrItem = PullRequest & { root: string; provider: string };

export function matchesFilter(p: PullRequest, filter: PrFilter): boolean {
  switch (filter) {
    case 'review':
      return p.review_requested;
    case 'assigned':
      return p.assigned;
    case 'mine':
      return p.mine;
    case 'mentioned':
      return p.mentioned;
    default:
      return true;
  }
}

export type PrGroup = 'waiting' | 'mine' | 'drafts' | 'others';

/** Newest first within each group; empty groups are left out. */
export function groupPulls<T extends PullRequest>(items: T[]): { group: PrGroup; items: T[] }[] {
  const of = (p: T): PrGroup => (p.mine ? 'mine' : p.draft ? 'drafts' : p.review_requested ? 'waiting' : 'others');
  const sorted = [...items].sort((a, b) => (Date.parse(b.updated) || 0) - (Date.parse(a.updated) || 0));
  return (['waiting', 'mine', 'others', 'drafts'] as const)
    .map((group) => ({ group, items: sorted.filter((p) => of(p) === group) }))
    .filter((g) => g.items.length > 0);
}

/** One entry per request: a repository and its worktrees can be open as tabs and list the same ones. */
export function dedupe<T extends PullRequest>(items: T[]): T[] {
  const seen = new Set<string>();
  return items.filter((p) => !seen.has(p.url) && !!seen.add(p.url));
}

export const searchText = (p: PullRequest) => `#${p.number} ${p.title} ${p.author} ${p.head}`;

/** Folder for a request's worktree: beside the repository, named after it. */
export function worktreePath(root: string, number: number): string {
  return `${root.replace(/[\\/]+$/, '')}-pr-${number}`;
}
