import { describe, expect, it } from 'vitest';
import type { PullRequest } from './ipc/bindings/PullRequest';
import { addDetails, dedupe, groupPulls, keepDetails, matchesFilter, savedRow, waitingDiffers, worktreePath , descriptionParts, githubImage } from './pulls';

const pr = (number: number, over: Partial<PullRequest> = {}): PullRequest => ({
  number, title: `t${number}`, url: `https://h/pull/${number}`, state: 'OPEN', draft: false, author: 'a', head: 'h', base: 'main', fork: false,
  updated: `2026-01-0${number}T00:00:00Z`, description: '', reviewers: [], review: '', checks: null, conflicts: false,
  additions: null, deletions: null, files: null, mine: false, review_requested: false, review_required: true, assigned: false, mentioned: false, ...over,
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

describe('background refresh', () => {
  it('keeps loaded details until new ones arrive', () => {
    const old = [pr(1, { description: 'why', checks: { passed: 1, failed: 0, running: 0 }, files: 2 })];
    const [kept, added] = keepDetails([pr(1, { title: 'new' }), pr(2)], old);
    expect([kept.title, kept.description, kept.files, kept.checks?.passed]).toEqual(['new', 'why', 2, 1]);
    expect(added.description).toBe('');
    const [detailed] = addDetails([kept], [{ number: 1, description: '', checks: null, additions: 3, deletions: 0, files: 1 }]);
    expect([detailed.title, detailed.description, detailed.checks, detailed.files]).toEqual(['new', '', null, 1]);
  });

  it('saves rows without descriptions or reviewer names', () => {
    const row = savedRow(pr(1, { description: 'private', reviewers: [{ name: 'bo', status: 'pending', required: true }] }));
    expect([row.title, row.description, row.reviewers]).toEqual(['t1', '', []]);
  });

  it('notices a request that is new, updated or no longer waiting', () => {
    const listed = [pr(1, { review_requested: true }), pr(2)];
    const ref = (p: PullRequest) => ({ url: p.url, updated: p.updated });
    expect(waitingDiffers([ref(listed[0])], listed)).toBe(false);
    expect(waitingDiffers([ref(listed[0]), ref(listed[1])], listed)).toBe(true);
    expect(waitingDiffers([{ ...ref(listed[0]), updated: 'later' }], listed)).toBe(true);
    expect(waitingDiffers([], listed)).toBe(true);
    expect(waitingDiffers([], undefined)).toBe(false);
    expect(waitingDiffers([ref(listed[0])], undefined)).toBe(true);
  });
});

describe('description images', () => {
  const asset = 'https://github.com/user-attachments/assets/0b1c2d3e-0000-1111-2222-333344445555';

  it('splits Markdown and HTML images from the text', () => {
    const parts = descriptionParts(`Before ![a](https://x.test/image%20(2).png) mid <img width="5" src="${asset}" alt="b" /> after`);
    expect(parts.map((p) => ('image' in p ? [p.image, p.alt] : p.text))).toEqual(['Before ', ['https://x.test/image%20(2).png', 'a'], ' mid ', [asset, 'b'], ' after']);
    expect(descriptionParts('[link](https://x.test) only')).toEqual([{ text: '[link](https://x.test) only' }]);
  });

  it('uses the signed link and leaves other hosts unloaded', () => {
    const signed = 'https://private-user-images.githubusercontent.com/1/2-0b1c2d3e-0000-1111-2222-333344445555.png?jwt=x';
    expect(githubImage(asset, [signed])).toBe(signed);
    expect(githubImage(asset, [])).toBe(asset);
    expect(githubImage('https://tracker.test/a.png', [signed])).toBeNull();
  });
});
