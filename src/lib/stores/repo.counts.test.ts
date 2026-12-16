import { describe, expect, it, vi } from 'vitest';

let remote = { ahead: 1, behind: 0 };

vi.mock('../ipc', () => {
  const quiet = () => Promise.resolve([]);
  const status = (root: string) => ({ root, branch: { oid: root, head: 'main', upstream: 'origin/main', ahead: 2, behind: 0 }, entries: [], operation: null });
  return {
    errorMessage: (e: unknown) => String(e),
    ipc: new Proxy(
      {
        openRepo: (root: string) => Promise.resolve(status(root)),
        getStatus: (root: string) => Promise.resolve(status(root)),
        branches: () => Promise.resolve([{ name: 'main', current: true, ...remote }]),
      } as Record<string, unknown>,
      { get: (t, k: string) => t[k] ?? quiet },
    ),
  };
});

import { repo } from './repo.svelte';

describe('tab sync counts', () => {
  it('keeps the counts of a tab that is left, and updates them after a background fetch', async () => {
    await repo.open('/a');
    await repo.open('/b');
    expect(repo.syncOf('/a')).toEqual({ ahead: 2, behind: 0 });
    remote = { ahead: 2, behind: 3 };
    await repo.fetchInBackground('/a');
    expect(repo.syncOf('/a')).toEqual({ ahead: 2, behind: 3 });
    await repo.closeTab('/a');
    expect(repo.syncOf('/a')).toEqual({ ahead: 0, behind: 0 });
  });
});
