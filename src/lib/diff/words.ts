// Word-level (intra-line) diff and side-by-side row layout. Pure functions so they can be tested
// without a DOM; DiffView only renders what they return.
import type { DiffLine } from '../ipc';

export interface Seg {
  text: string;
  changed: boolean;
}

/** Words, runs of whitespace, and single punctuation characters. */
export function tokenize(s: string): string[] {
  return s.match(/\s+|[\p{L}\p{N}_]+|[^\s\p{L}\p{N}_]/gu) ?? [];
}

/** Lines with more tokens than this are not diffed word by word (the O(n*m) table would be too big). */
const MAX_TOKENS = 400;
/** Below this share of unchanged text the two lines are different lines, not an edit; highlighting would be noise. */
const MIN_SIMILARITY = 0.4;

function merge(segs: Seg[]): Seg[] {
  const out: Seg[] = [];
  for (const s of segs) {
    if (!s.text) continue;
    const last = out[out.length - 1];
    if (last && last.changed === s.changed) last.text += s.text;
    else out.push({ ...s });
  }
  return out;
}

/**
 * Compare two versions of a line. Returns the segments of each side with changed words flagged,
 * or `null` when the lines are too different (or too long) for word highlighting to help.
 */
export function wordDiff(a: string, b: string): { a: Seg[]; b: Seg[] } | null {
  const ta = tokenize(a);
  const tb = tokenize(b);
  if (ta.length > MAX_TOKENS || tb.length > MAX_TOKENS) return null;
  const n = ta.length;
  const m = tb.length;
  // Longest common subsequence over tokens.
  const lcs: number[][] = Array.from({ length: n + 1 }, () => new Array<number>(m + 1).fill(0));
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      lcs[i][j] = ta[i] === tb[j] ? lcs[i + 1][j + 1] + 1 : Math.max(lcs[i + 1][j], lcs[i][j + 1]);
    }
  }
  const sa: Seg[] = [];
  const sb: Seg[] = [];
  let i = 0;
  let j = 0;
  let same = 0;
  while (i < n && j < m) {
    if (ta[i] === tb[j]) {
      sa.push({ text: ta[i], changed: false });
      sb.push({ text: tb[j], changed: false });
      same += ta[i].length;
      i++;
      j++;
    } else if (lcs[i + 1][j] >= lcs[i][j + 1]) {
      sa.push({ text: ta[i++], changed: true });
    } else {
      sb.push({ text: tb[j++], changed: true });
    }
  }
  while (i < n) sa.push({ text: ta[i++], changed: true });
  while (j < m) sb.push({ text: tb[j++], changed: true });
  const longest = Math.max(a.length, b.length);
  if (longest === 0 || same / longest < MIN_SIMILARITY) return null;
  return { a: merge(sa), b: merge(sb) };
}

/** Pair each run of removed lines with the run of added lines right after it, line for line. */
export function intraLine(lines: Pick<DiffLine, 'kind' | 'text'>[]): Map<number, Seg[]> {
  const out = new Map<number, Seg[]>();
  let i = 0;
  while (i < lines.length) {
    if (lines[i].kind !== 'del') {
      i++;
      continue;
    }
    const dels: number[] = [];
    while (i < lines.length && lines[i].kind === 'del') dels.push(i++);
    const adds: number[] = [];
    while (i < lines.length && lines[i].kind === 'add') adds.push(i++);
    for (let k = 0; k < Math.min(dels.length, adds.length); k++) {
      const d = wordDiff(lines[dels[k]].text, lines[adds[k]].text);
      if (d) {
        out.set(dels[k], d.a);
        out.set(adds[k], d.b);
      }
    }
  }
  return out;
}

export interface SplitRow {
  /** Index into the hunk's lines for each side; `null` leaves that side blank. */
  left: number | null;
  right: number | null;
  /** True for the "\ No newline" marker, which spans both sides. */
  meta?: boolean;
}

/** Side-by-side rows: context on both sides, removed lines left, added lines right, runs aligned. */
export function splitRows(lines: Pick<DiffLine, 'kind'>[]): SplitRow[] {
  const rows: SplitRow[] = [];
  let i = 0;
  while (i < lines.length) {
    const k = lines[i].kind;
    if (k === 'context') {
      rows.push({ left: i, right: i });
      i++;
    } else if (k === 'meta') {
      rows.push({ left: i, right: i, meta: true });
      i++;
    } else {
      const dels: number[] = [];
      const adds: number[] = [];
      while (i < lines.length && lines[i].kind === 'del') dels.push(i++);
      while (i < lines.length && lines[i].kind === 'add') adds.push(i++);
      for (let r = 0; r < Math.max(dels.length, adds.length); r++) {
        rows.push({ left: dels[r] ?? null, right: adds[r] ?? null });
      }
    }
  }
  return rows;
}

export interface InlineRow {
  /** `chg`: a removed and an added line shown as one; `ctx`/`add`/`del`: a single line; `meta`: "\ No newline". */
  kind: 'ctx' | 'add' | 'del' | 'chg' | 'meta';
  /** Index into the hunk's lines. For `chg` this is the added line; `old` is the removed one. */
  line: number;
  old?: number;
}

/**
 * Rows for the inline layout. A removed line and the added line it was word-diffed against become one `chg` row;
 * every other line keeps a row of its own. `words` is the result of {@link intraLine} for the same lines.
 */
export function inlineRows(lines: Pick<DiffLine, 'kind'>[], words: Map<number, unknown>): InlineRow[] {
  const rows: InlineRow[] = [];
  let i = 0;
  while (i < lines.length) {
    const k = lines[i].kind;
    if (k === 'context' || k === 'meta') {
      rows.push({ kind: k === 'meta' ? 'meta' : 'ctx', line: i });
      i++;
      continue;
    }
    const dels: number[] = [];
    const adds: number[] = [];
    while (i < lines.length && lines[i].kind === 'del') dels.push(i++);
    while (i < lines.length && lines[i].kind === 'add') adds.push(i++);
    for (let r = 0; r < Math.max(dels.length, adds.length); r++) {
      const d = dels[r];
      const a = adds[r];
      if (d !== undefined && a !== undefined && words.has(d) && words.has(a)) rows.push({ kind: 'chg', line: a, old: d });
      else {
        if (d !== undefined) rows.push({ kind: 'del', line: d });
        if (a !== undefined) rows.push({ kind: 'add', line: a });
      }
    }
  }
  return rows;
}

export type InlinePiece<T> = T & { op: 'same' | 'del' | 'add' };

/**
 * Interleave the old and new versions of a line into one run of pieces. `a` and `b` are the two sides' segments
 * (possibly cut further, e.g. by syntax tokens); unchanged text is emitted once, taking its extra fields from `b`.
 */
export function mergeInline<T extends Seg>(a: T[], b: T[]): InlinePiece<T>[] {
  const out: InlinePiece<T>[] = [];
  let i = 0;
  let j = 0;
  let oa = 0; // offset into a[i]
  let ob = 0; // offset into b[j]
  while (i < a.length || j < b.length) {
    if (i < a.length && a[i].changed) {
      out.push({ ...a[i], text: a[i].text.slice(oa), op: 'del' });
      i++;
      oa = 0;
    } else if (j < b.length && b[j].changed) {
      out.push({ ...b[j], text: b[j].text.slice(ob), op: 'add' });
      j++;
      ob = 0;
    } else if (i < a.length && j < b.length) {
      const take = Math.min(a[i].text.length - oa, b[j].text.length - ob);
      out.push({ ...b[j], text: b[j].text.slice(ob, ob + take), op: 'same' });
      oa += take;
      ob += take;
      if (oa >= a[i].text.length) (i++, (oa = 0));
      if (ob >= b[j].text.length) (j++, (ob = 0));
    } else if (i < a.length) {
      // Unchanged text left on only one side: cannot happen for a real word diff, but never drop text.
      out.push({ ...a[i], text: a[i].text.slice(oa), op: 'same' });
      i++;
      oa = 0;
    } else {
      out.push({ ...b[j], text: b[j].text.slice(ob), op: 'same' });
      j++;
      ob = 0;
    }
  }
  return out.filter((p) => p.text);
}

/** 1536 -> "1.5 KB". */
export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ['KB', 'MB', 'GB'];
  let v = n / 1024;
  let u = 0;
  while (v >= 1024 && u < units.length - 1) {
    v /= 1024;
    u++;
  }
  return `${v >= 10 ? Math.round(v) : Math.round(v * 10) / 10} ${units[u]}`;
}

const IMAGE_EXT = /\.(png|jpe?g|gif|webp|bmp|ico)$/i;

/** Raster formats the image diff can show (SVG is text and diffs as text). */
export function isImagePath(path: string): boolean {
  return IMAGE_EXT.test(path);
}

/** SVG is text, so it keeps its textual diff and offers the rendered images as an extra view. */
export function isSvgPath(path: string): boolean {
  return /\.svg$/i.test(path);
}
