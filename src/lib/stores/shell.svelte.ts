import { errorMessage, ipc } from '../ipc';
import { repo } from './repo.svelte';

export interface ShellEntry {
  line: string;
  code: number | null;
  out: string;
}

const HISTORY_LIMIT = 100;
/** Entries kept in the command log; older output is dropped so a long session does not hold it all. */
const ENTRY_LIMIT = 50;
/** Characters of output kept per entry. */
const OUT_LIMIT = 50_000;

/** Command lines typed into the command log, with their output and an up/down history. */
class ShellStore {
  entries = $state.raw<ShellEntry[]>([]);
  running = $state(false);
  /** Whether the prompt is shown. Hidden by default; the command log opens by itself while it is shown. */
  open = $state(false);
  /** Bumped on every request to focus the prompt. */
  focusRev = $state(0);
  history: string[] = [];
  #cursor = 0;

  /** Run `line` in the open repository, then refresh what the command may have changed. */
  async run(line: string): Promise<void> {
    line = line.trim();
    const root = repo.root;
    if (!line || !root || this.running) return;
    this.history = [...this.history.filter((h) => h !== line), line].slice(-HISTORY_LIMIT);
    this.#cursor = this.history.length;
    this.running = true;
    try {
      const r = await ipc.runShell(root, line);
      this.add({ line, code: r.code, out: [r.stdout, r.stderr].filter(Boolean).join('\n').replace(/\n+$/, '').slice(-OUT_LIMIT) });
    } catch (e) {
      const cancelled = (e as { kind?: string } | null)?.kind === 'Cancelled';
      this.add({ line, code: null, out: cancelled ? 'cancelled' : errorMessage(e) });
    } finally {
      this.running = false;
      void repo.refresh();
      void repo.refreshLog();
    }
  }

  private add(e: ShellEntry) {
    this.entries = [...this.entries, e].slice(-ENTRY_LIMIT);
  }

  async cancel(): Promise<void> {
    const root = repo.root;
    if (root && this.running) await ipc.cancelOp(root).catch(() => {});
  }

  /** Step through earlier lines: -1 is older, +1 newer. Returns the line to show, `''` past the newest. */
  step(dir: -1 | 1): string {
    this.#cursor = Math.min(this.history.length, Math.max(0, this.#cursor + dir));
    return this.history[this.#cursor] ?? '';
  }

  toggle() {
    this.open = !this.open;
    if (this.open) this.focusRev++;
  }

  clear() {
    this.entries = [];
  }
}

export const shell = new ShellStore();
