import { beforeEach, describe, expect, it, vi } from 'vitest';

const status = (oid: string) => ({ root: '/a', branch: { oid, head: 'main', upstream: null }, entries: [], operation: null });
let oid = '1';

vi.mock('../ipc', () => {
  const quiet = () => Promise.resolve([]);
  return {
    errorMessage: (e: unknown) => String(e),
    ipc: new Proxy({ getStatus: () => Promise.resolve(status(oid)), pull: () => Promise.resolve(status(oid)) } as Record<string, unknown>, { get: (t, k: string) => t[k] ?? quiet }),
  };
});

import { repo } from './repo.svelte';

vi.stubGlobal('document', { visibilityState: 'visible' });

beforeEach(() => {
  oid = '1';
  repo.status = status(oid) as never;
  repo.error = 'kept';
});

describe('repo.refreshFor', () => {
  it('changes nothing visible when refs are touched but the status is the same', async () => {
    const { status: before, statusRev, historyRev } = repo;
    const done = repo.refreshFor(['refs', 'log']);
    expect(repo.busy).toBe(false);
    await done;
    expect(repo.status).toBe(before);
    expect(repo.statusRev).toBe(statusRev);
    expect(repo.historyRev).toBe(historyRev);
    expect(repo.error).toBe('kept');
  });

  it.each([['refs'], ['status']] as const)('picks up a moved HEAD from a %s event', async (scope) => {
    const { statusRev, historyRev } = repo;
    oid = '2';
    await repo.refreshFor([scope]);
    expect(repo.status?.branch.oid).toBe('2');
    expect(repo.statusRev).toBe(statusRev + 1);
    expect(repo.historyRev).toBe(historyRev + 1);
  });
});

describe('repo.sync pull', () => {
  it.each([['2', 1], ['1', 0]])('signals History only when the tip moves (to %s)', async (tip, bumps) => {
    const { pulledRev } = repo;
    oid = tip;
    await repo.sync('pull');
    expect(repo.pulledRev).toBe(pulledRev + bumps);
  });
});
