import { describe, expect, it } from 'vitest';
import { groupByFolder, splitName } from './branchName';

describe('splitName', () => {
  it('leaves short names whole', () => {
    expect(splitName('main')).toEqual({ dir: '', head: 'main', tail: '' });
    expect(splitName('feature/settings-sync')).toEqual({ dir: 'feature/', head: 'settings-sync', tail: '' });
  });

  it('keeps whole trailing words in the tail', () => {
    const s = splitName('feature/GIT-482-lane-routing-for-octopus-merges');
    expect(s).toEqual({ dir: 'feature/', head: 'GIT-482-lane-routing-for-', tail: 'octopus-merges' });
    expect(s.dir + s.head + s.tail).toBe('feature/GIT-482-lane-routing-for-octopus-merges');
  });

  it('can drop the folder', () => {
    expect(splitName('fix/windows-paths-with-unicode-and-spaces', { dir: false }).dir).toBe('');
  });

  it('never loses characters for a single long word', () => {
    const s = splitName('averyveryveryverylongbranchnamewithoutseparators');
    expect(s.head + s.tail).toBe('averyveryveryverylongbranchnamewithoutseparators');
  });
});

describe('groupByFolder', () => {
  it('groups by the last folder prefix', () => {
    const g = groupByFolder(['main', 'feature/a', 'feature/b', 'dependabot/cargo/serde'], (x) => x);
    expect([...g.entries()]).toEqual([
      ['', ['main']],
      ['feature', ['feature/a', 'feature/b']],
      ['dependabot/cargo', ['dependabot/cargo/serde']],
    ]);
  });
});
