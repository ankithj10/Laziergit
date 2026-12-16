import { describe, expect, it } from 'vitest';
import { AutoFetcher, BACKGROUND_FETCH_SECONDS } from './autoFetch';

const flush = () => new Promise((r) => setTimeout(r));
const slow = BACKGROUND_FETCH_SECONDS * 1000;

function setup(blocked: string[] = []) {
  const calls: string[] = [];
  const held: (() => void)[] = [];
  const fetcher = new AutoFetcher(
    (root) => !blocked.includes(root),
    (root) => {
      calls.push(root);
      return new Promise<void>((done) => held.push(done));
    },
  );
  const release = async () => {
    held.splice(0).forEach((done) => done());
    await flush();
  };
  return { fetcher, calls, release };
}

describe('AutoFetcher', () => {
  it('fetches the active tab and one background tab at a time', async () => {
    const { fetcher, calls, release } = setup();
    fetcher.tick(['/a', '/b', '/c'], '/b', 60, true, 1000);
    expect(calls).toEqual(['/b', '/a']);
    fetcher.tick(['/a', '/b', '/c'], '/b', 60, true, 5000);
    expect(calls).toEqual(['/b', '/a']);
    await release();
    fetcher.tick(['/a', '/b', '/c'], '/b', 60, true, 9000);
    expect(calls).toEqual(['/b', '/a', '/c']);
  });

  it('repeats the active tab on the interval and background tabs less often', async () => {
    const { fetcher, calls, release } = setup();
    fetcher.tick(['/a', '/b'], '/a', 60, true, 1000);
    await release();
    fetcher.tick(['/a', '/b'], '/a', 60, true, 61_000);
    expect(calls).toEqual(['/a', '/b', '/a']);
    await release();
    fetcher.tick(['/a', '/b'], '/a', 60, true, 1000 + slow);
    expect(calls).toEqual(['/a', '/b', '/a', '/a', '/b']);
  });

  it('does not let a tab that cannot be fetched hold up the others', () => {
    const { fetcher, calls } = setup(['/b']);
    fetcher.tick(['/a', '/b', '/c'], '/a', 60, true, 1000);
    expect(calls).toEqual(['/a', '/c']);
  });

  it('never fetches a tab twice at once, even when it becomes active', () => {
    const { fetcher, calls } = setup();
    fetcher.tick(['/a', '/b'], '/a', 60, true, 1000);
    fetcher.tick(['/a', '/b'], '/b', 60, true, 1000 + slow);
    expect(calls).toEqual(['/a', '/b']);
  });

  it('fetches only the active tab unless every tab is asked for, and remembers times across switches', async () => {
    const { fetcher, calls, release } = setup();
    fetcher.tick(['/a', '/b'], '/a', 60, false, 1000);
    await release();
    fetcher.tick(['/a', '/b'], '/b', 60, false, 5000);
    await release();
    fetcher.tick(['/a', '/b'], '/a', 60, false, 9000);
    expect(calls).toEqual(['/a', '/b']);
  });
});
