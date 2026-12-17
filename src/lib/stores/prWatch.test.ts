import { describe, expect, it } from 'vitest';
import { PR_BACKOFF_MS, PR_FOCUS_MS, PR_WATCH_MS, PrWatch } from './prWatch';

const flush = () => new Promise((r) => setTimeout(r));

function setup() {
  const calls: string[][] = [];
  const held: ((ok: boolean) => void)[] = [];
  const watch = new PrWatch((roots) => {
    calls.push(roots);
    return new Promise<boolean>((done) => held.push(done));
  });
  const finish = async (ok = true) => {
    held.splice(0).forEach((done) => done(ok));
    await flush();
  };
  return { watch, calls, finish };
}

describe('PrWatch', () => {
  it('checks at once, then on the interval, never twice at the same time', async () => {
    const { watch, calls, finish } = setup();
    watch.tick(['/a'], false, 0);
    watch.tick(['/a'], false, PR_WATCH_MS);
    expect(calls).toHaveLength(1);
    await finish();
    watch.tick(['/a'], false, PR_WATCH_MS - 1);
    expect(calls).toHaveLength(1);
    watch.tick(['/a'], false, PR_WATCH_MS);
    expect(calls).toHaveLength(2);
  });

  it('checks a newly opened repository without waiting', async () => {
    const { watch, calls, finish } = setup();
    watch.tick(['/a'], false, 0);
    await finish();
    watch.tick(['/a', '/b'], false, 1000);
    expect(calls).toEqual([['/a'], ['/a', '/b']]);
  });

  it('checks sooner on return to the window', async () => {
    const { watch, calls, finish } = setup();
    watch.tick(['/a'], false, 0);
    await finish();
    watch.tick(['/a'], true, PR_FOCUS_MS - 1);
    expect(calls).toHaveLength(1);
    watch.tick(['/a'], true, PR_FOCUS_MS);
    expect(calls).toHaveLength(2);
  });

  it('backs off after failures, whatever asks', async () => {
    const { watch, calls, finish } = setup();
    watch.tick(['/a'], false, 0);
    await finish(false);
    watch.tick(['/a', '/b'], true, PR_WATCH_MS * 2 - 1);
    expect(calls).toHaveLength(1);
    let now = PR_WATCH_MS * 2;
    watch.tick(['/a'], false, now);
    expect(calls).toHaveLength(2);
    for (let i = 0; i < 8; i++) {
      await finish(false);
      now += PR_BACKOFF_MS;
      watch.tick(['/a'], false, now);
    }
    expect(calls).toHaveLength(10);
  });
});
