import { describe, expect, it } from 'vitest';
import { group, splitPath } from './status';
import type { StatusEntry } from './ipc/index';

const e = (over: Partial<StatusEntry>): StatusEntry => ({
  path: 'a', orig_path: null, staged: null, unstaged: null, xy: '..', submodule: false, ...over,
});

describe('group', () => {
  it('puts partially staged files in both groups', () => {
    const g = group([e({ path: 'x', staged: 'modified', unstaged: 'modified' })]);
    expect(g.staged).toHaveLength(1);
    expect(g.unstaged).toHaveLength(1);
  });
  it('isolates conflicts', () => {
    const g = group([e({ staged: 'conflicted', unstaged: 'conflicted' })]);
    expect(g.conflicted).toHaveLength(1);
    expect(g.staged).toHaveLength(0);
  });
});

describe('splitPath', () => {
  it('splits dir and name', () => {
    expect(splitPath('src/lib/a.ts')).toEqual({ dir: 'src/lib/', name: 'a.ts' });
    expect(splitPath('a.ts')).toEqual({ dir: '', name: 'a.ts' });
  });
});
