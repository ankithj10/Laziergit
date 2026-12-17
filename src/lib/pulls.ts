// Pure helpers for the pull request inbox: which requests a filter shows and how they are grouped.
import type { PrDetails } from './ipc/bindings/PrDetails';
import type { PrRef } from './ipc/bindings/PrRef';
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

/** Waiting on the user's required review: what the toolbar badge counts. */
export const isWaiting = (p: PullRequest) => p.review_requested && p.review_required && !p.draft;

/** A fresh listing, keeping the details already loaded until the new ones arrive. */
export function keepDetails<T extends PullRequest>(items: T[], old: T[]): T[] {
  const known = new Map(old.map((p) => [p.url, p]));
  return items.map((p) => {
    const o = known.get(p.url);
    if (!o) return p;
    const { description, checks, additions, deletions, files } = o;
    return { ...p, description: p.description || description, checks: p.checks ?? checks, additions: p.additions ?? additions, deletions: p.deletions ?? deletions, files: p.files ?? files };
  });
}

export function addDetails<T extends PullRequest>(items: T[], details: PrDetails[]): T[] {
  const found = new Map(details.map((d) => [d.number, d]));
  return items.map((p) => ({ ...p, ...found.get(p.number) }));
}

/** What a saved row needs. Descriptions and reviewer names are not written to disk. */
export const savedRow = <T extends PullRequest>(p: T): T => ({ ...p, description: '', reviewers: [], additions: null, deletions: null, files: null });

/**
 * Whether the requests waiting on the user differ from what a listing shows: one is new, was updated or is
 * no longer waiting. Without a listing, any waiting request counts.
 */
export function waitingDiffers(waiting: PrRef[], listed: PullRequest[] | undefined): boolean {
  if (!listed) return waiting.length > 0;
  const shown = listed.filter(isWaiting);
  return shown.length !== waiting.length || waiting.some((w) => !shown.some((p) => p.url === w.url && p.updated === w.updated));
}

export type DescriptionPart = { text: string } | { image: string; alt: string; raw: string };

/** A description split at its images, written as Markdown `![alt](url)` or as an HTML `<img>` tag. */
export function descriptionParts(text: string): DescriptionPart[] {
  const found = /!\[([^\]\n]*)\]\(\s*<?(https:\/\/(?:[^\s()<>]|\([^\s()<>]*\))+)>?(?:\s+"[^"\n]*")?(?:\s+=\d*x\d*)?\s*\)|<img\b[^>]*?\bsrc\s*=\s*["'](https:\/\/[^"'\s]+)["'][^>]*>/gi;
  const parts: DescriptionPart[] = [];
  let end = 0;
  for (const m of text.matchAll(found)) {
    if (m.index > end) parts.push({ text: text.slice(end, m.index) });
    const alt = m[1] ?? /\balt\s*=\s*["']([^"']*)["']/i.exec(m[0])?.[1] ?? '';
    parts.push({ image: m[2] ?? m[3], alt, raw: m[0] });
    end = m.index + m[0].length;
  }
  if (end < text.length) parts.push({ text: text.slice(end) });
  return parts;
}

/**
 * Where a GitHub description's image can be shown from: the signed link for the same upload, else the
 * address itself when GitHub serves it. `null` for images hosted elsewhere, which are not loaded.
 */
export function githubImage(image: string, links: string[]): string | null {
  const id = /\/user-attachments\/assets\/([0-9a-f-]{36})/i.exec(image)?.[1];
  const signed = id && links.find((l) => l.includes(id));
  if (signed) return signed;
  return /^https:\/\/([a-z0-9-]+\.githubusercontent\.com|github\.com\/user-attachments)\//i.test(image) ? image : null;
}

/** Folder for a request's worktree: beside the repository, named after it. */
export function worktreePath(root: string, number: number): string {
  return `${root.replace(/[\\/]+$/, '')}-pr-${number}`;
}
