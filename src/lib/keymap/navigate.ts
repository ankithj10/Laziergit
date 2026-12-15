// Keeps the movement keys useful when focus is not in a list: on a tab, a toolbar button or empty space.
// The panels' own `*.next` / `*.prev` / `*.first` / `*.last` actions do the moving (so rebinding applies here too);
// this only decides which list they should act on and puts focus there.
import { layout } from '../stores/layout.svelte';
import { pane } from '../stores/pane.svelte';
import { keyOf, keymap, listAllActions } from './actions.svelte';

export type ListId = 'files' | 'commits' | 'commitfiles' | 'branches' | 'compare';

/** The sidebar sections behind its tabs. The stack, worktree and submodule rows under them are not a place to land. */
const TABBED = ':is([data-sec="branches"], [data-sec="remotes"], [data-sec="stashes"], [data-sec="tags"])';

/** `selected` is where the cursor already is; `first` is where it starts when the list has no cursor yet. */
const LISTS: Record<ListId, { selected: string[]; first?: string }> = {
  files: { selected: ['.f.sel .nm[data-path]'], first: '.nm[data-path]' },
  // The commit list is windowed: with its selected row scrolled away, the list itself takes focus.
  commits: { selected: ['.cr.sel', ''] },
  commitfiles: { selected: ['.ff.sel'], first: '.ff' },
  branches: {
    selected: [`${TABBED} .srow.sel > .item`, `${TABBED} .srow.cur > .item`],
    first: `${TABBED} .srow > .item`,
  },
  compare: { selected: ['.f.sel'], first: '.f' },
};

const MOVE = /\.(next|prev|first|last)$/;

const isList = (v: string | undefined): v is ListId => !!v && Object.hasOwn(LISTS, v);
const visible = (el: Element) => el.getClientRects().length > 0;

/** What the user last clicked or focused, for when focus itself has fallen back to the page. */
let touched: Element | null = null;
let lastList: ListId | null = null;

function listAt(el: Element): ListId | null {
  if (el.closest('.side')) return 'branches';
  const ctx = el.closest<HTMLElement>('[data-ctx]')?.dataset.ctx;
  return isList(ctx) ? ctx : null;
}

/** Remember where the user has been. Returns the cleanup. */
export function trackNavigation(): () => void {
  const note = (e: Event) => {
    if (!(e.target instanceof Element)) return;
    touched = e.target;
    lastList = listAt(e.target) ?? lastList;
  };
  document.addEventListener('pointerdown', note, true);
  document.addEventListener('focusin', note);
  return () => {
    document.removeEventListener('pointerdown', note, true);
    document.removeEventListener('focusin', note);
  };
}

/** The row to focus in a list, and whether it is the list's cursor. */
function rowOf(list: ListId): { el: HTMLElement; cursor: boolean } | null {
  // The closed drawer of a narrow window is off screen, not hidden.
  if (list === 'branches' && layout.narrow && !layout.drawer) return null;
  const root = document.querySelector(list === 'branches' ? '.side .scroll' : `[data-ctx="${list}"]`);
  if (!root) return null;
  const { selected, first } = LISTS[list];
  for (const sel of first ? [...selected, first] : selected) {
    const el = sel ? [...root.querySelectorAll<HTMLElement>(sel)].find(visible) : (root as HTMLElement);
    if (el && visible(el)) return { el, cursor: sel !== first };
  }
  return null;
}

/** Put focus on a list's cursor. False when the list is not on screen or has no rows. */
export function focusList(list: ListId): boolean {
  const row = rowOf(list);
  row?.el.focus();
  return !!row;
}

/** ArrowDown in a filter box steps down into the list it filters. */
export function leaveFilter(e: KeyboardEvent): boolean {
  const el = e.target;
  if (!(el instanceof HTMLInputElement) || el.dataset.filter === undefined || keyOf(e) !== 'arrowdown') return false;
  const list: ListId | null = el.closest('.side') ? 'branches' : el.closest('.files') ? 'files' : el.closest('.list-col') ? 'commits' : null;
  if (!list || !focusList(list)) return false;
  e.preventDefault();
  return true;
}

/** Left and right walk a tab strip, selecting as they go. */
function stepTab(el: Element | null, key: string): boolean {
  if (key !== 'arrowleft' && key !== 'arrowright') return false;
  const tab = el?.closest('[role="tab"]');
  const tabs = [...(tab?.closest('[role="tablist"]')?.querySelectorAll<HTMLElement>('[role="tab"]') ?? [])];
  const i = tabs.indexOf(tab as HTMLElement);
  if (i < 0) return false;
  const next = tabs[(i + (key === 'arrowright' ? 1 : tabs.length - 1)) % tabs.length];
  next.focus();
  next.click();
  return true;
}

/** True inside something the arrow keys would scroll, such as the diff. */
function scrolls(el: Element): boolean {
  for (let n: Element | null = el; n && n !== document.body; n = n.parentElement) {
    if (n.scrollHeight > n.clientHeight && /auto|scroll/.test(getComputedStyle(n).overflowY)) return true;
  }
  return false;
}

/** Handle a key that no action took. True when it moved something. */
export function navigate(e: KeyboardEvent): boolean {
  if (e.defaultPrevented) return false;
  const active = document.activeElement;
  // These use the arrows themselves, and an open dialog owns the keyboard.
  if (active?.matches('input, textarea, select, [role="separator"], [contenteditable="true"]')) return false;
  if (document.querySelector('[role="dialog"], [role="alertdialog"]')) return false;

  const key = keyOf(e);
  const at = active && active !== document.body ? active : touched?.isConnected ? touched : null;
  if (stepTab(at, key)) {
    e.preventDefault();
    return true;
  }

  const moves = listAllActions().filter((a) => a.context && isList(a.context) && MOVE.test(a.id) && keymap.keysOf(a).includes(key));
  if (!moves.length) return false;

  const here = at ? listAt(at) : null;
  // A named key (not `j` / `k`) in a scrolled area keeps its native job.
  if (!here && at && e.key.length > 1 && scrolls(at)) return false;

  const panel: ListId | null = at?.closest('.files') ? 'files' : at?.closest('.list-col') ? 'commits' : null;
  // From inside the sidebar the keys stay in the sidebar, even when its current tab is empty.
  const candidates = here === 'branches' ? [here] : [here, panel, lastList, pane.active, 'compare', 'files', 'commits', 'branches'] as const;
  for (const list of candidates) {
    if (!list) continue;
    const row = rowOf(list);
    if (!row) continue;
    e.preventDefault();
    row.el.focus();
    const move = moves.find((a) => a.context === list);
    // Coming down from a tab, or into a list with no cursor, the first press only lands on a row.
    const landing = !!move && /\.(next|prev)$/.test(move.id) && (!row.cursor || !!at?.closest('[role="tab"]'));
    if (move && !landing && (move.enabled?.() ?? true)) void move.run();
    return true;
  }
  return false;
}
