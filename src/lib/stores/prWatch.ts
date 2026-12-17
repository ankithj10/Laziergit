/** How often to look for review requests while the window is visible. */
export const PR_WATCH_MS = 5 * 60_000;
/** Returning to the window checks again when the last answer is at least this old. */
export const PR_FOCUS_MS = 3 * 60_000;
/** The longest wait after repeated failures. */
export const PR_BACKOFF_MS = 60 * 60_000;

/**
 * Decides when to run the background pull request check: at once for a repository not looked at yet, then on
 * a slow interval and on return to the window. One check runs at a time, and failures double the wait.
 */
export class PrWatch {
  private last = -Infinity;
  private failures = 0;
  private running = false;
  private seen = new Set<string>();

  /** `check` resolves to `false` when something failed. */
  constructor(private check: (roots: string[]) => Promise<boolean>) {}

  /** `returned` marks the window having just been focused again. */
  tick(roots: string[], returned = false, now = Date.now()) {
    if (this.running || !roots.length) return;
    let wait = returned ? PR_FOCUS_MS : PR_WATCH_MS;
    if (this.failures) wait = Math.min(PR_WATCH_MS * 2 ** this.failures, PR_BACKOFF_MS);
    else if (roots.some((r) => !this.seen.has(r))) wait = 0;
    if (now - this.last < wait) return;
    this.last = now;
    this.running = true;
    this.seen = new Set(roots);
    const done = (ok: boolean) => {
      this.running = false;
      this.failures = ok ? 0 : this.failures + 1;
    };
    void this.check(roots).then(done, () => done(false));
  }
}
