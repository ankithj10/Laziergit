import { describe, expect, it } from 'vitest';
import { fuzzyFilter } from './filter';

const id = (s: string) => s;
const names = ['main', 'feature/branch-ui', 'fix/login', 'release/1.0'];

describe('fuzzyFilter', () => {
  it('returns everything for an empty or blank query', () => {
    expect(fuzzyFilter(names, '', id)).toEqual(names);
    expect(fuzzyFilter(names, '   ', id)).toEqual(names);
  });
  it('matches substrings case-insensitively', () => {
    expect(fuzzyFilter(names, 'LOGIN', id)).toEqual(['fix/login']);
  });
  it('matches scattered characters in order', () => {
    expect(fuzzyFilter(names, 'fbu', id)).toEqual(['feature/branch-ui']);
    expect(fuzzyFilter(names, 'xyz', id)).toEqual([]);
  });
  it('keeps the original order by default', () => {
    expect(fuzzyFilter(['b-fix', 'a-fix', 'fix'], 'fix', id)).toEqual(['b-fix', 'a-fix', 'fix']);
  });
  it('ranks substring hits above fuzzy ones, earliest first, when asked', () => {
    expect(fuzzyFilter(['f-i-x', 'a-fix', 'fix'], 'fix', id, true)).toEqual(['fix', 'a-fix', 'f-i-x']);
  });
  it('does not mutate the input', () => {
    const copy = [...names];
    fuzzyFilter(names, 'f', id, true);
    expect(names).toEqual(copy);
  });
});
