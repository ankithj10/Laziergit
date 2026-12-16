/** Background tabs are fetched at most this often (seconds), however short the chosen interval is. */
export const BACKGROUND_FETCH_SECONDS = 300;
/** How often to look for a tab that is due. Also the gap between two background fetches. */
export const FETCH_TICK_MS = 4000;

/**
 * Decides which open tabs to fetch. The active tab follows the chosen interval; the others, when `all` is set,
 * a slower one.
 * At most one background fetch runs at a time, and it never delays the active tab's.
 */
export class AutoFetcher {
  private last = new Map<string, number>();
  private running = new Set<string>();
  private backgroundRunning = false;

  /** `ready` says whether a tab can be fetched right now; one that cannot is tried again on the next tick. */
  constructor(
    private ready: (root: string, active: boolean) => boolean,
    private fetch: (root: string, active: boolean) => Promise<void>,
  ) {}

  tick(tabs: string[], active: string | null, every: number, all: boolean, now = Date.now()) {
    for (const root of this.last.keys()) if (!tabs.includes(root)) this.last.delete(root);
    if (active) this.start(active, true, every, now);
    if (!all) return;
    // Longest-waiting first, so a tab cannot be starved by the ones before it.
    const others = tabs.filter((t) => t !== active).sort((a, b) => (this.last.get(a) ?? 0) - (this.last.get(b) ?? 0));
    for (const root of others) {
      if (this.backgroundRunning) break;
      this.start(root, false, Math.max(every, BACKGROUND_FETCH_SECONDS), now);
    }
  }

  private start(root: string, active: boolean, seconds: number, now: number) {
    const last = this.last.get(root);
    if (this.running.has(root) || (last !== undefined && now - last < seconds * 1000) || !this.ready(root, active)) return;
    this.last.set(root, now);
    this.running.add(root);
    if (!active) this.backgroundRunning = true;
    const done = () => {
      this.running.delete(root);
      if (!active) this.backgroundRunning = false;
    };
    void this.fetch(root, active).then(done, done);
  }
}
