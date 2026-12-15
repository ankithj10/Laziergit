import { beforeEach, describe, expect, it, vi } from 'vitest';

const status = (root: string) => ({ root, branch: { oid: root, head: 'main', upstream: null }, entries: [], operation: null });
/** Branch loads wait here until the test releases them, so it controls which tab is active when they land. */
let held: { root: string; release: () => void }[] = [];

vi.mock('../ipc', () => {
  const quiet = () => Promise.resolve([]);
  return {
    errorMessage: (e: unknown) => String(e),
    ipc: new Proxy(
      {
        openRepo: (root: string) => Promise.resolve(status(root)),
        getStatus: (root: string) => Promise.resolve(status(root)),
        stage: (root: string) => Promise.resolve(status(root)),
        closeRepo: () => Promise.resolve(),
        branches: (root: string) => new Promise((done) => held.push({ root, release: () => done([{ name: root }]) })),
      } as Record<string, unknown>,
      { get: (t, k: string) => t[k] ?? quiet },
    ),
  };
});

import { repo } from './repo.svelte';

const flush = () => new Promise((r) => setTimeout(r));
const release = async () => {
  held.splice(0).forEach((h) => h.release());
  await flush();
};
const names = () => repo.branches.map((b) => b.name);

beforeEach(async () => {
  for (const tab of [...repo.tabs]) await repo.closeTab(tab);
  held = [];
});

describe('switching tabs while lists are loading', () => {
  it('drops a branch list that lands after its tab was left, and reloads it on return', async () => {
    await repo.open('/a');
    await repo.open('/b');
    await release();
    expect(names()).toEqual(['/b']);
    await repo.activate('/a');
    await release();
    expect(names()).toEqual(['/a']);
  });

  it('never shows the previous tab\'s branches under a newly opened one', async () => {
    await repo.open('/a');
    await release();
    await repo.open('/b');
    expect(names()).toEqual([]);
  });

  it('ignores the result of an operation that finishes on another tab', async () => {
    await repo.open('/a');
    await repo.open('/b');
    await repo.activate('/a');
    const staging = repo.stage(['f']);
    await repo.activate('/b');
    await staging;
    expect(repo.root).toBe('/b');
  });
});
