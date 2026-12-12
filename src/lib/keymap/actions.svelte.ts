// Action registry (plan section 6): every user action is one entry. The palette, key hints,
// menus and (later) custom commands all read from here.
import { effectiveKeys, parseOverrides, type Overrides } from './bindings';

export interface Action {
  id: string;
  title: string;
  /** Default keys; the user's overrides (below) take precedence. */
  keys: string[];
  /** Panel (`data-ctx` in the DOM) this action belongs to. It only fires while focus is inside that panel; absent = global. */
  context?: string;
  /** Short label for the status bar while this action's panel has focus. */
  hint?: string;
  /** Keep out of the command palette (e.g. cursor movement). */
  hidden?: boolean;
  danger?: boolean;
  enabled?: () => boolean;
  run: () => void | Promise<void>;
}

const OVERRIDES_KEY = 'lazier-git.keymap';

function loadOverrides(): Overrides {
  try {
    return parseOverrides(localStorage.getItem(OVERRIDES_KEY));
  } catch {
    return {};
  }
}

class Keymap {
  overrides = $state<Overrides>(loadOverrides());
  /** True while the settings screen is recording a key; global shortcuts must stand down. */
  capturing = $state(false);

  keysOf(a: Pick<Action, 'id' | 'keys'>): string[] {
    return effectiveKeys(a.id, a.keys, this.overrides);
  }

  isOverridden(id: string): boolean {
    return Object.hasOwn(this.overrides, id);
  }

  private save() {
    try {
      localStorage.setItem(OVERRIDES_KEY, JSON.stringify(this.overrides));
    } catch {
      /* bindings then last for this session only */
    }
  }

  set(id: string, keys: string[]) {
    this.overrides = { ...this.overrides, [id]: [...new Set(keys)] };
    this.save();
  }

  reset(id: string) {
    const { [id]: _removed, ...rest } = this.overrides;
    this.overrides = rest;
    this.save();
  }

  /** Merge imported overrides over the current ones. */
  merge(more: Overrides) {
    this.overrides = { ...this.overrides, ...more };
    this.save();
  }

  resetAll() {
    this.overrides = {};
    this.save();
  }
}

export const keymap = new Keymap();

const registry = new Map<string, Action>();

export function registerAction(a: Action): () => void {
  registry.set(a.id, a);
  return () => registry.delete(a.id);
}

/** Actions that are currently available (their `enabled` guard passes). */
export function listActions(): Action[] {
  return [...registry.values()].filter((a) => a.enabled?.() ?? true);
}

/** Every registered action regardless of state, for the settings screen. */
export function listAllActions(): Action[] {
  return [...registry.values()];
}

/** Normalise a KeyboardEvent to lazygit-like key syntax, e.g. "ctrl+k", "enter", "p". */
export function keyOf(e: KeyboardEvent): string {
  const chord = e.ctrlKey || e.metaKey || e.altKey;
  const named = e.key.length > 1;
  // A shifted letter is its own character ("P"); only chords and named keys carry an explicit "shift".
  const shift = e.shiftKey && (chord || named);
  const mods = [e.ctrlKey || e.metaKey ? 'ctrl' : '', e.altKey ? 'alt' : '', shift ? 'shift' : ''].filter(Boolean);
  const k = named ? e.key.toLowerCase() : chord ? e.key.toLowerCase() : e.key;
  return [...mods, e.key === ' ' ? 'space' : k].join('+');
}

/** The panel an element sits in: the nearest ancestor carrying `data-ctx`, or null. */
export function contextOf(el: EventTarget | null): string | null {
  return el instanceof Element ? (el.closest<HTMLElement>('[data-ctx]')?.dataset.ctx ?? null) : null;
}

/** Panel that currently has focus, for the status bar's key hints. */
export const focusCtx = $state<{ ctx: string | null }>({ ctx: null });

/** Keep `focusCtx` in step with the DOM. Returns the cleanup. */
export function trackFocus(): () => void {
  const update = () => { focusCtx.ctx = contextOf(document.activeElement); };
  const later = () => queueMicrotask(update);
  document.addEventListener('focusin', update);
  document.addEventListener('focusout', later);
  return () => {
    document.removeEventListener('focusin', update);
    document.removeEventListener('focusout', later);
  };
}

/** Run the action bound to this key: the focused panel's own actions first, then the global ones. */
export function dispatchKey(e: KeyboardEvent, ctx: string | null = null): boolean {
  const k = keyOf(e);
  const live = listActions().filter((a) => keymap.keysOf(a).includes(k));
  const hit = (ctx && live.find((a) => a.context === ctx)) || live.find((a) => !a.context);
  if (!hit) return false;
  e.preventDefault();
  // A focused button would otherwise click on the space key's release, after the action has already run.
  if (k === 'space') window.addEventListener('keyup', (up) => up.preventDefault(), { once: true, capture: true });
  void hit.run();
  return true;
}

/** Enabled actions of one panel that have a status-bar hint. */
export function hintsFor(ctx: string): { key: string; label: string }[] {
  return listActions()
    .filter((a) => a.context === ctx && a.hint)
    .map((a) => ({ key: keymap.keysOf(a)[0] ?? '', label: a.hint! }))
    .filter((h) => h.key);
}

/** Subsequence fuzzy match; returns a score (higher is better) or -1 when it does not match. */
export function fuzzyScore(query: string, text: string): number {
  const q = query.toLowerCase();
  const t = text.toLowerCase();
  if (!q) return 0;
  let qi = 0;
  let score = 0;
  let prev = -2;
  for (let i = 0; i < t.length && qi < q.length; i++) {
    if (t[i] === q[qi]) {
      score += prev === i - 1 ? 3 : 1;
      if (i === 0 || t[i - 1] === ' ') score += 2;
      prev = i;
      qi++;
    }
  }
  return qi === q.length ? score : -1;
}
