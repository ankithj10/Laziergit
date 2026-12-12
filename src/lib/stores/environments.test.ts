import { beforeEach, describe, expect, it } from 'vitest';
import { environments, parseEnvironments } from './environments.svelte';

beforeEach(() => {
  environments.list = [];
  environments.editing = null;
});

describe('parseEnvironments', () => {
  it('returns nothing for missing or broken data', () => {
    expect(parseEnvironments(null)).toEqual([]);
    expect(parseEnvironments('{oops')).toEqual([]);
    expect(parseEnvironments('{}')).toEqual([]);
  });

  it('drops malformed entries and de-duplicates repos', () => {
    const raw = JSON.stringify([
      { id: 'a', name: ' Work ', repos: ['/x', '/x', ' /y ', 3] },
      { id: 'b', name: '', repos: ['/x'] },
      { id: 'c', name: 'Empty', repos: [] },
      { name: 'No id', repos: ['/x'] },
    ]);
    expect(parseEnvironments(raw)).toEqual([{ id: 'a', name: 'Work', repos: ['/x', '/y'] }]);
  });
});

describe('environment store', () => {
  it('saves a new environment and assigns an id', () => {
    expect(environments.save({ id: '', name: 'Work', repos: ['/a', '/b'] })).toBe(true);
    expect(environments.list).toHaveLength(1);
    expect(environments.list[0].id).not.toBe('');
  });

  it('rejects empty names, duplicate names and empty repo lists', () => {
    environments.save({ id: '', name: 'Work', repos: ['/a'] });
    expect(environments.save({ id: '', name: '  ', repos: ['/a'] })).toBe(false);
    expect(environments.save({ id: '', name: 'work', repos: ['/a'] })).toBe(false);
    expect(environments.save({ id: '', name: 'Other', repos: [] })).toBe(false);
    expect(environments.list).toHaveLength(1);
  });

  it('lets an environment keep its own name when edited', () => {
    environments.save({ id: '', name: 'Work', repos: ['/a'] });
    const e = environments.list[0];
    expect(environments.save({ ...e, repos: ['/a', '/b'] })).toBe(true);
    expect(environments.list).toHaveLength(1);
    expect(environments.list[0].repos).toEqual(['/a', '/b']);
  });

  it('removes an environment', () => {
    environments.save({ id: '', name: 'Work', repos: ['/a'] });
    environments.remove(environments.list[0].id);
    expect(environments.list).toEqual([]);
  });

  it('edits a copy, not the stored environment', () => {
    environments.save({ id: '', name: 'Work', repos: ['/a'] });
    environments.startEdit(environments.list[0].id);
    environments.editing!.repos.push('/b');
    expect(environments.list[0].repos).toEqual(['/a']);
  });
});
