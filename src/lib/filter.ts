// List filtering shared by the sidebar, file list, reflog and others.
import { fuzzyScore } from './keymap/actions.svelte';

/**
 * Keep the items whose text matches `query`: a case-insensitive substring always matches, and
 * otherwise a fuzzy subsequence (so "fbr" finds "feature/branch"). Original order is kept unless
 * `rank` is set, which sorts best matches first.
 */
export function fuzzyFilter<T>(items: readonly T[], query: string, text: (item: T) => string, rank = false): T[] {
  const q = query.trim();
  if (!q) return [...items];
  const scored: { item: T; score: number; i: number }[] = [];
  items.forEach((item, i) => {
    const t = text(item);
    const sub = t.toLowerCase().indexOf(q.toLowerCase());
    // A substring hit outranks any scattered fuzzy match; earlier hits rank higher.
    const score = sub >= 0 ? 1000 - sub : fuzzyScore(q, t);
    if (score >= 0) scored.push({ item, score, i });
  });
  if (rank) scored.sort((a, b) => b.score - a.score || a.i - b.i);
  return scored.map((s) => s.item);
}
