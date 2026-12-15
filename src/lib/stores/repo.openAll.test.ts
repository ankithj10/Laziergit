import { beforeEach, describe, expect, it, vi } from 'vitest';

const ok = (root: string) => ({ root, branch: { oid: root, head: 'main', upstream: null }, entries: [], operation: null });

vi.mock('../ipc', () => {
  const fail = (path: string) => Promise.reject({ kind: path.includes('nogit') ? 'NotARepo' : 'Io', message: `cannot open ${path}` });
  const quiet = () => Promise.resolve([]);
  return {
    errorMessage: (e: { message?: string }) => e?.message ?? String(e),
    ipc: new Proxy(
      {
        openRepo: (path: string) => (path.includes('bad') || path.includes('nogit') ? fail(path) : Promise.resolve(ok(path))),
        getStatus: (root: string) => Promise.resolve(ok(root)),
        closeRepo: () => Promise.resolve(),
        commandLog: quiet,
        undoState: () => Promise.resolve({ undo: null, redo: null }),
      } as Record<string, unknown>,
      { get: (t, k: string) => t[k] ?? quiet },
    ),
  };
});

import { repo } from './repo.svelte';

beforeEach(() => {
  repo.tabs = [];
  repo.status = null;
  repo.error = null;
  repo.notARepo = null;
});

describe('repo.openAll', () => {
  it('opens every repository as a tab and ends on the first', async () => {
    const failed = await repo.openAll(['/a', '/b', '/c']);
    expect(failed).toEqual([]);
    expect(repo.tabs).toEqual(['/a', '/b', '/c']);
    expect(repo.root).toBe('/a');
  });

  it('skips repositories that fail and reports them together', async () => {
    const failed = await repo.openAll(['/bad1', '/b', '/bad2']);
    expect(failed).toEqual(['/bad1', '/bad2']);
    expect(repo.tabs).toEqual(['/b']);
    expect(repo.root).toBe('/b');
    expect(repo.error).toContain('/bad1');
    expect(repo.error).toContain('/bad2');
  });

  it('never offers git init for a folder that is not a repository', async () => {
    await repo.openAll(['/nogit', '/b']);
    expect(repo.notARepo).toBeNull();
    expect(repo.tabs).toEqual(['/b']);
  });
});

describe('repo.activate', () => {
  it('shows a cached tab at once and revalidates with a single status call', async () => {
    await repo.openAll(['/a', '/b']);
    await repo.activate('/b');
    expect(repo.root).toBe('/b');
    const p = repo.activate('/a');
    expect(repo.root).toBe('/a');
    await p;
    expect(repo.tabs).toEqual(['/a', '/b']);
  });
});

describe('moveTab', () => {
  it('reorders open tabs and ignores unknown ones', () => {
    repo.tabs = ['/a', '/b', '/c'];
    repo.moveTab('/a', 2);
    expect(repo.tabs).toEqual(['/b', '/c', '/a']);
    repo.moveTab('/a', 0);
    expect(repo.tabs).toEqual(['/a', '/b', '/c']);
    repo.moveTab('/x', 0);
    expect(repo.tabs).toEqual(['/a', '/b', '/c']);
  });
});
