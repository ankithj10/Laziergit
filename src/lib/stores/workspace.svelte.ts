/**
 * Free-form workspace layout.
 *
 * Each panel is a rectangle in "unit space": x/y/w/h are fractions of (work area size + GAP). A panel's pixel box is
 *   left = x * (W + GAP),  width = w * (W + GAP) - GAP
 * so two panels that touch in unit space (b.x === a.x + a.w) are exactly GAP px apart at any window size, and a panel
 * touching 0 or 1 sits flush with the edge of the work area. Positions are continuous, so panels can be placed and
 * sized to the pixel; snapping to edges is done while dragging.
 */

export type PanelId = 'branches' | 'files' | 'commits' | 'diff';
export const PANELS: PanelId[] = ['branches', 'files', 'commits', 'diff'];
export interface Rect { x: number; y: number; w: number; h: number }
export type Layout = Record<PanelId, Rect>;
export type Edge = 'n' | 's' | 'e' | 'w' | 'ne' | 'nw' | 'se' | 'sw';

/** Space between panels in px; keep in step with the gutter in App.svelte. */
export const GAP = 10;
/** Smallest panel, in px. */
export const MIN_W_PX = 220;
export const MIN_H_PX = 140;
/** A dragged edge snaps to a neighbour's edge (or the work-area edge) within this many px. */
export const SNAP_PX = 8;
const KEY = 'lazier-git.workspaceLayout.v3';
const EPS = 1e-6;

/** Conversion from px to unit space for the current work area. */
export interface Limits { minW: number; minH: number; snapX: number; snapY: number }

export function limitsFor(width: number, height: number, snap = true): Limits {
  const uw = width + GAP;
  const uh = height + GAP;
  return { minW: (MIN_W_PX + GAP) / uw, minH: (MIN_H_PX + GAP) / uh, snapX: snap ? SNAP_PX / uw : 0, snapY: snap ? SNAP_PX / uh : 0 };
}

export const DEFAULT_LAYOUT: Layout = {
  branches: { x: 0, y: 0, w: 0.2, h: 0.5 },
  files: { x: 0, y: 0.5, w: 0.2, h: 0.5 },
  commits: { x: 0.2, y: 0, w: 0.34, h: 1 },
  diff: { x: 0.54, y: 0, w: 0.46, h: 1 },
};

const round = (v: number) => Math.round(v * 1e5) / 1e5;
const span = (a0: number, a1: number, b0: number, b1: number) => a0 < b1 - EPS && b0 < a1 - EPS;

export function overlaps(a: Rect, b: Rect): boolean {
  return span(a.x, a.x + a.w, b.x, b.x + b.w) && span(a.y, a.y + a.h, b.y, b.y + b.h);
}
const collides = (r: Rect, others: Rect[]) => others.some((o) => overlaps(r, o));
const sameRect = (a: Rect, b: Rect) => Math.abs(a.x - b.x) + Math.abs(a.y - b.y) + Math.abs(a.w - b.w) + Math.abs(a.h - b.h) < 1e-4;

/** The nearest of `targets` to `pos` within `thr`, or pos itself. */
function snapTo(pos: number, targets: number[], thr: number): number {
  let best = pos;
  let bestD = thr;
  for (const t of targets) {
    const d = Math.abs(t - pos);
    if (d <= bestD) { best = t; bestD = d; }
  }
  return best;
}
/** The smallest shift that puts one of `edges` on one of `targets`, or 0 when none is within `thr`. */
function shiftFor(edges: number[], targets: number[], thr: number): number {
  let best = 0;
  let bestD = Infinity;
  for (const e of edges) for (const t of targets) {
    const d = Math.abs(t - e);
    if (d <= thr && d < bestD) { best = t - e; bestD = d; }
  }
  return best;
}
const xTargets = (others: Rect[]) => [0, 1, ...others.flatMap((o) => [o.x, o.x + o.w])];
const yTargets = (others: Rect[]) => [0, 1, ...others.flatMap((o) => [o.y, o.y + o.h])];

/**
 * Move by (dx, dy) in unit space. Edges snap to the work area and to neighbours; the result never overlaps another
 * panel. When the straight move would collide, the panel slides along one axis, else stays at `last`.
 */
export function moveRect(from: Rect, dx: number, dy: number, others: Rect[], lim: Limits, last: Rect = from): Rect {
  const fit = (x: number, y: number): Rect => ({ x: Math.min(1 - from.w, Math.max(0, x)), y: Math.min(1 - from.h, Math.max(0, y)), w: from.w, h: from.h });
  let x = from.x + dx;
  let y = from.y + dy;
  const xt = xTargets(others);
  const yt = yTargets(others);
  const sx = shiftFor([x, x + from.w], xt, lim.snapX);
  const sy = shiftFor([y, y + from.h], yt, lim.snapY);
  x += sx;
  y += sy;
  const cand = fit(x, y);
  if (!collides(cand, others)) return cand;
  const alongX = fit(cand.x, last.y);
  if (!collides(alongX, others)) return alongX;
  const alongY = fit(last.x, cand.y);
  if (!collides(alongY, others)) return alongY;
  return last;
}

/** Resize from an edge or corner by (dx, dy) in unit space. Edges snap, and growth stops at neighbouring panels. */
export function resizeRect(from: Rect, edge: Edge, dx: number, dy: number, others: Rect[], lim: Limits): Rect {
  let { x, y, w, h } = from;
  const xt = xTargets(others);
  const yt = yTargets(others);
  if (edge.includes('e')) {
    let r = snapTo(from.x + from.w + dx, xt, lim.snapX);
    r = Math.min(1, Math.max(r, Math.min(from.x + from.w, from.x + lim.minW)));
    for (const o of others) if (span(y, y + h, o.y, o.y + o.h) && o.x >= from.x + from.w - EPS) r = Math.min(r, o.x);
    w = r - x;
  } else if (edge.includes('w')) {
    const right = from.x + from.w;
    let l = snapTo(from.x + dx, xt, lim.snapX);
    l = Math.max(0, Math.min(l, Math.max(from.x, right - lim.minW)));
    for (const o of others) if (span(y, y + h, o.y, o.y + o.h) && o.x + o.w <= from.x + EPS) l = Math.max(l, o.x + o.w);
    x = l;
    w = right - l;
  }
  if (edge.includes('s')) {
    let b = snapTo(from.y + from.h + dy, yt, lim.snapY);
    b = Math.min(1, Math.max(b, Math.min(from.y + from.h, from.y + lim.minH)));
    for (const o of others) if (span(x, x + w, o.x, o.x + o.w) && o.y >= from.y + from.h - EPS) b = Math.min(b, o.y);
    h = b - y;
  } else if (edge.includes('n')) {
    const bottom = from.y + from.h;
    let t = snapTo(from.y + dy, yt, lim.snapY);
    t = Math.max(0, Math.min(t, Math.max(from.y, bottom - lim.minH)));
    for (const o of others) if (span(x, x + w, o.x, o.x + o.w) && o.y + o.h <= from.y + EPS) t = Math.max(t, o.y + o.h);
    y = t;
    h = bottom - t;
  }
  return { x: round(x), y: round(y), w: round(w), h: round(h) };
}

/** An alignment line to draw while dragging: `u` is in unit space; `end` marks a right/bottom edge (which sits GAP px before u). */
export interface Guide { axis: 'x' | 'y'; u: number; end: boolean }

/** Edges of `r` that line up with the work-area edge or a neighbour. */
export function guidesFor(r: Rect, others: Rect[]): Guide[] {
  const out: Guide[] = [];
  const near = (a: number, ts: number[]) => ts.some((t) => Math.abs(t - a) < 1e-4);
  const xt = xTargets(others);
  const yt = yTargets(others);
  if (near(r.x, xt) && r.x > 1e-4) out.push({ axis: 'x', u: r.x, end: false });
  if (near(r.x + r.w, xt) && r.x + r.w < 1 - 1e-4) out.push({ axis: 'x', u: r.x + r.w, end: true });
  if (near(r.y, yt) && r.y > 1e-4) out.push({ axis: 'y', u: r.y, end: false });
  if (near(r.y + r.h, yt) && r.y + r.h < 1 - 1e-4) out.push({ axis: 'y', u: r.y + r.h, end: true });
  return out;
}

/** Read a stored layout; anything missing, malformed or overlapping means "use the default" (null). */
export function parseLayout(raw: string | null): Layout | null {
  if (!raw) return null;
  try {
    const v = JSON.parse(raw);
    if (!v || typeof v !== 'object') return null;
    const out = {} as Layout;
    for (const id of PANELS) {
      const r = v[id];
      if (!r || ![r.x, r.y, r.w, r.h].every((n: unknown) => typeof n === 'number' && Number.isFinite(n))) return null;
      if (r.x < -EPS || r.y < -EPS || r.w <= 0 || r.h <= 0 || r.x + r.w > 1 + EPS || r.y + r.h > 1 + EPS) return null;
      out[id] = { x: r.x, y: r.y, w: r.w, h: r.h };
    }
    for (let i = 0; i < PANELS.length; i++) for (let j = i + 1; j < PANELS.length; j++) if (overlaps(out[PANELS[i]], out[PANELS[j]])) return null;
    return out;
  } catch {
    return null;
  }
}

class WorkspaceStore {
  /** The layout in use: the saved one, or the default. The default is an ordinary layout, so customizing never changes how things look until a panel is moved. */
  layout = $state<Layout>((typeof localStorage === 'undefined' ? null : parseLayout(localStorage.getItem(KEY))) ?? structuredClone(DEFAULT_LAYOUT));
  /** Layout mode: panels are covered by drag and resize frames. */
  editing = $state(false);

  /** The layout differs from the default. */
  get custom() {
    return PANELS.some((id) => !sameRect(this.layout[id], DEFAULT_LAYOUT[id]));
  }

  /** CSS custom properties for the work area: each panel's rectangle in unit space. */
  get cssVars() {
    const l = this.layout;
    return PANELS.map((id) => `--ws-${id}-x:${l[id].x};--ws-${id}-y:${l[id].y};--ws-${id}-w:${l[id].w};--ws-${id}-h:${l[id].h}`).join(';');
  }

  others(id: PanelId): Rect[] {
    return PANELS.filter((p) => p !== id).map((p) => this.layout[p]);
  }

  begin() {
    this.editing = true;
  }

  done() {
    this.editing = false;
  }

  set(id: PanelId, r: Rect) {
    this.layout = { ...this.layout, [id]: { x: round(r.x), y: round(r.y), w: round(r.w), h: round(r.h) } };
  }

  persist() {
    try {
      if (this.custom) localStorage.setItem(KEY, JSON.stringify(this.layout));
      else localStorage.removeItem(KEY);
    } catch {
      /* storage unavailable: the layout lasts for this session */
    }
  }

  /** Back to the default layout. */
  reset() {
    this.layout = structuredClone(DEFAULT_LAYOUT);
    this.editing = false;
    this.persist();
  }
}

export const workspace = new WorkspaceStore();
