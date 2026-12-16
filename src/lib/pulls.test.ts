import { describe, expect, it } from 'vitest';
import type { PullRequest } from './ipc/bindings/PullRequest';
import { dedupe, groupPulls, matchesFilter, worktreePath } from './pulls';

const pr = (number: number, over: Partial<PullRequest> = {}): PullRequest => ({
  number, title: `t${number}`, url: `https://h/pull/${number}`, state: 'OPEN', draft: false, author: 'a', head: 'h', base: 'main', fork: false,
  updated: `2026-01-0${number}T00:00:00Z`, description: '', reviewers: [], review: '', checks: null, conflicts: false,
  additions: null, deletions: null, files: null, mine: false, review_requested: false, assigned: false, mentioned: false, ...over,
});

describe('pull request inbox', () => {
  it('filters by the user’s part', () => {
    const p = pr(1, { review_requested: true });
    expect(matchesFilter(p, 'review')).toBe(true);
    expect(matchesFilter(p, 'mine')).toBe(false);
    expect(matchesFilter(p, 'all')).toBe(true);
  });

  it('groups with waiting first, own drafts as own, newest first', () => {
    const groups = groupPulls([pr(1, { draft: true }), pr(2, { mine: true, draft: true }), pr(3), pr(4, { review_requested: true }), pr(5)]);
    expect(groups.map((g) => [g.group, g.items.map((p) => p.number)])).toEqual([
      ['waiting', [4]], ['mine', [2]], ['others', [5, 3]], ['drafts', [1]],
    ]);
  });

  it('lists a request once', () => {
    expect(dedupe([pr(1), pr(1), pr(2)]).map((p) => p.number)).toEqual([1, 2]);
  });

  it('puts a worktree beside the repository', () => {
    expect(worktreePath('C:/dev/app/', 7)).toBe('C:/dev/app-pr-7');
  });
});
