// Pure helpers for user key bindings. No Svelte, no DOM state: easy to test, and the registry
// (actions.svelte.ts) only adds reactivity on top.

/** Action id -> keys. An empty list means "disabled"; a missing id means "use the default". */
export type Overrides = Record<string, string[]>;

const MODIFIER_KEYS = new Set(['Control', 'Shift', 'Alt', 'Meta', 'AltGraph', 'CapsLock']);

/** True for a keydown that is just a modifier being held, which can never be a binding on its own. */
export function isModifierOnly(key: string): boolean {
  return MODIFIER_KEYS.has(key);
}

/** Parse the stored overrides defensively: anything malformed is dropped rather than trusted. */
export function parseOverrides(raw: string | null): Overrides {
  if (!raw) return {};
  try {
    const v: unknown = JSON.parse(raw);
    if (!v || typeof v !== 'object' || Array.isArray(v)) return {};
    const out: Overrides = {};
    for (const [id, keys] of Object.entries(v as Record<string, unknown>)) {
      if (Array.isArray(keys) && keys.every((k) => typeof k === 'string' && k.length > 0 && k.length < 40)) {
        out[id] = [...new Set(keys as string[])];
      }
    }
    return out;
  } catch {
    return {};
  }
}

export function effectiveKeys(id: string, defaults: string[], overrides: Overrides): string[] {
  return Object.hasOwn(overrides, id) ? overrides[id] : defaults;
}

export interface Bindable {
  id: string;
  title: string;
  keys: string[];
  /** Panel the action belongs to; absent means global. */
  context?: string;
}

/**
 * The other action that already uses `key` in the same context, if any. Actions in different panels may share a key,
 * and a panel's key shadows a global one inside that panel, so neither counts as a conflict.
 */
export function findConflict(key: string, exceptId: string, actions: Bindable[]): Bindable | null {
  const me = actions.find((a) => a.id === exceptId);
  return actions.find((a) => a.id !== exceptId && a.context === me?.context && a.keys.includes(key)) ?? null;
}

const LABELS: Record<string, string> = {
  ctrl: 'Ctrl',
  alt: 'Alt',
  shift: 'Shift',
  space: 'Space',
  enter: 'Enter',
  escape: 'Esc',
  tab: 'Tab',
  arrowup: '↑',
  arrowdown: '↓',
  arrowleft: '←',
  arrowright: '→',
};

/** `ctrl+shift+f` -> `Ctrl+Shift+F`; a bare character keeps its case (`Z`). */
export function formatKey(key: string): string {
  // A literal "+" key (or "ctrl++") leaves empty parts after the split; restore it.
  const parts = key.split('+');
  const plus = key === '+' || key.endsWith('++');
  const mods = plus ? parts.slice(0, -2) : parts;
  return [...mods, ...(plus ? ['+'] : [])]
    .map((p) => LABELS[p] ?? (p.length === 1 && key !== '+' && key.includes('+') ? p.toUpperCase() : p.length <= 1 ? p : p[0].toUpperCase() + p.slice(1)))
    .join('+');
}

const LG_NAMED: Record<string, string> = {
  space: 'space', enter: 'enter', esc: 'escape', tab: 'tab', backspace: 'backspace', delete: 'delete',
  pgup: 'pageup', pgdown: 'pagedown', home: 'home', end: 'end', insert: 'insert',
  up: 'arrowup', down: 'arrowdown', left: 'arrowleft', right: 'arrowright', backtab: 'shift+tab',
};

/**
 * Convert one lazygit key (`<c-r>`, `<a-x>`, `<ctrl+shift+up>`, `<f5>`, `p`, `<disabled>`) to our syntax.
 * Returns null for `<disabled>`, empty or unrecognised input.
 */
export function fromLazygitKey(raw: string): string | null {
  const s = raw.trim();
  if (!s || s === '<disabled>') return null;
  if (!(s.startsWith('<') && s.endsWith('>') && s.length > 2)) return s.length === 1 ? s : null;
  const parts = s.slice(1, -1).toLowerCase().split(/[-+]/).filter(Boolean);
  if (parts.length === 0) return null;
  const mods: string[] = [];
  let key = parts[parts.length - 1];
  for (const m of parts.slice(0, -1)) {
    const mod = m === 'c' || m === 'ctrl' ? 'ctrl' : m === 'a' || m === 'alt' ? 'alt' : m === 's' || m === 'shift' ? 'shift' : null;
    if (!mod) return null;
    if (!mods.includes(mod)) mods.push(mod);
  }
  if (key in LG_NAMED) key = LG_NAMED[key];
  else if (!/^(f([1-9]|1[0-2])|[a-z0-9]|[`~!@#$%^&*()_+=[\]{};:'",./?\|<>-])$/.test(key)) return null;
  const order = ['ctrl', 'alt', 'shift'];
  return [...order.filter((m) => mods.includes(m)), key].join('+').replace('shift+shift', 'shift');
}

/**
 * Import `{ actionId: "<c-r>" | ["a", "<c-b>"] }` using lazygit key syntax. Unknown action ids and keys that do not
 * parse are reported, not trusted; an empty or all-`<disabled>` list disables the action.
 */
export function importLazygitKeys(raw: string, knownIds: Set<string>): { overrides: Overrides; skipped: string[] } {
  const overrides: Overrides = {};
  const skipped: string[] = [];
  let v: unknown;
  try {
    v = JSON.parse(raw);
  } catch {
    return { overrides, skipped: ['not valid JSON'] };
  }
  if (!v || typeof v !== 'object' || Array.isArray(v)) return { overrides, skipped: ['expected an object of action ids'] };
  for (const [id, val] of Object.entries(v as Record<string, unknown>)) {
    const list = typeof val === 'string' ? [val] : Array.isArray(val) && val.every((x) => typeof x === 'string') ? (val as string[]) : null;
    if (!knownIds.has(id) || !list) {
      skipped.push(id);
      continue;
    }
    const keys = list.map(fromLazygitKey);
    if (list.some((k, i) => keys[i] === null && k.trim() !== '' && k.trim() !== '<disabled>')) {
      skipped.push(id);
      continue;
    }
    overrides[id] = [...new Set(keys.filter((k): k is string => k !== null))];
  }
  return { overrides, skipped };
}
