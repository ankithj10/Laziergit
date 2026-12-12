export type Pane = 'files' | 'commits';

/** After the user deliberately works in the commit list, a clean→dirty tree does not steal the diff column for this long. */
export const PIN_MS = 10_000;

/**
 * Which panel owns the diff column: the working-tree file ("files") or the selected commit ("commits").
 *
 * `intent` is what the user (or a state change) last asked for. `active` is what actually shows:
 * the intent, unless that panel has nothing to show and the other does, so the column is never empty.
 */
class PaneStore {
  intent = $state<Pane>('commits');
  /** The working tree has changes, so the file panel can show a diff (a file is auto-selected). */
  hasFile = $state(false);
  /** A commit is selected, so the commit panel can show its detail. */
  hasCommit = $state(false);

  private pinned: { pane: Pane; at: number } | null = null;
  private root: string | null = null;
  private prevDirty: boolean | null = null;
  private prevConflicts = 0;

  readonly active = $derived.by((): Pane => {
    const has = { files: this.hasFile, commits: this.hasCommit };
    if (has[this.intent]) return this.intent;
    const other: Pane = this.intent === 'files' ? 'commits' : 'files';
    return has[other] ? other : 'commits';
  });

  /** The user touched a panel: it owns the column, and automatic switches to the other one hold off for a while. */
  claim(pane: Pane, now = Date.now()) {
    this.intent = pane;
    this.pinned = { pane, at: now };
  }

  /** Follow the repository state. Call whenever the status changes. */
  sync(root: string | null, dirty: boolean, conflicts: number, now = Date.now()) {
    if (root !== this.root) {
      // A different repository: start from what it has, and forget the old pin.
      this.root = root;
      this.prevDirty = null;
      this.prevConflicts = 0;
      this.pinned = null;
    }
    const first = this.prevDirty === null;
    const wasDirty = this.prevDirty;
    const hadConflicts = this.prevConflicts;
    this.prevDirty = dirty;
    this.prevConflicts = conflicts;

    // Conflicts (a merge, rebase or cherry-pick stopped) need resolving: always show them.
    if (conflicts > 0 && hadConflicts === 0) {
      this.intent = 'files';
      return;
    }
    if (first) {
      this.intent = dirty ? 'files' : 'commits';
      return;
    }
    if (wasDirty && !dirty) {
      // Committed, discarded or stashed the last change: show the commit (the newest one after a commit).
      this.intent = 'commits';
    } else if (!wasDirty && dirty) {
      const holding = this.pinned?.pane === 'commits' && now - this.pinned.at < PIN_MS;
      if (!holding) this.intent = 'files';
    }
  }
}

export const pane = new PaneStore();
