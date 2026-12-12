// In-app confirmation (the webview's native confirm() is unstyled and inconsistent with keyboard handling).
export interface ConfirmRequest {
  title: string;
  body: string;
  confirmLabel: string;
  danger: boolean;
  resolve: (ok: boolean) => void;
  /** Set by `choose`: one button per option instead of Confirm; `pick` reports which. */
  choices?: string[];
  pick?: (i: number) => void;
}

class ConfirmStore {
  current = $state<ConfirmRequest | null>(null);
  /** `performance.now()` when the current dialog opened; key events older than this are not answers. */
  private shownAt = 0;

  ask(title: string, body: string, opts: { confirmLabel?: string; danger?: boolean } = {}): Promise<boolean> {
    this.current?.resolve(false);
    return new Promise((resolve) => {
      this.shownAt = performance.now();
      this.current = { title, body, confirmLabel: opts.confirmLabel ?? 'Confirm', danger: opts.danger ?? false, resolve };
    });
  }

  /** A dialog with several actions (and Cancel). Resolves to the index picked, or null when dismissed. */
  choose(title: string, body: string, choices: string[]): Promise<number | null> {
    this.current?.resolve(false);
    return new Promise((resolve) => {
      this.shownAt = performance.now();
      this.current = { title, body, confirmLabel: '', danger: false, choices, resolve: () => resolve(null), pick: resolve };
    });
  }

  /**
   * Whether a key event may answer the open dialog. The keystroke that *opened* the dialog (Enter
   * in the command palette, for instance) is still being dispatched when the dialog appears and
   * would otherwise confirm it instantly, skipping the confirmation for dangerous actions.
   * Holding a key down must not confirm either.
   */
  acceptsKey(e: { timeStamp: number; repeat?: boolean }): boolean {
    return this.current !== null && !e.repeat && e.timeStamp > this.shownAt;
  }

  answer(ok: boolean) {
    // Enter on a multi-choice dialog takes its first (default) option.
    if (ok && this.current?.choices) return this.pick(0);
    this.current?.resolve(ok);
    this.current = null;
  }

  pick(i: number) {
    this.current?.pick?.(i);
    this.current = null;
  }
}

export const confirmDialog = new ConfirmStore();
