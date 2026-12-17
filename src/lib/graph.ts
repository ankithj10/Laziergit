/** Commit graph layout for the History list.
 *
 * Commits arrive newest first in topological order (`git log --topo-order`). We walk them once, keeping
 * `lanes`: for each column, the oid that column is waiting for next. Each row records what to draw
 * between its top and bottom edge, so rows can be rendered (and paged in) independently.
 *
 * `GraphLayout` is incremental and lazy: a new page only lays out its own commits, and the line segments are
 * not kept per row. It stores each row's lane and width plus a snapshot of the lane state every `CHUNK` rows,
 * and rebuilds the segments of the few rows on screen from the nearest snapshot. Memory stays small however
 * deep the history is scrolled. */

export interface GraphCommit {
  oid: string;
  parents: string[];
}

/** A line inside one row. Coordinates are lane indexes; `y` is 0 (top), 0.5 (node) or 1 (bottom). */
export interface Segment {
  x1: number;
  y1: 0 | 0.5;
  x2: number;
  y2: 0.5 | 1;
  /** Lane whose colour the line takes. */
  color: number;
  /** Row indexes of the child commits whose parent link this line is part of, and the parent they point at.
   *  Hovering a commit lights the lines where it is the parent or one of the children. */
  kin: number[];
  parent: string;
}

export interface GraphRow {
  lane: number;
  segments: Segment[];
  /** Columns in use at this row, for sizing. */
  width: number;
}

/** For each column: the oid it waits for next, and the rows of the children heading there.
 *  Entries are replaced, never edited, so a snapshot is a shallow copy of the array. */
type Lanes = ({ oid: string; kin: number[] } | null)[];

/** Rows between lane snapshots: the most work one segment lookup ever replays. */
const CHUNK = 256;
/** Replayed chunks kept around, so scrolling inside a few of them costs nothing. */
const CHUNK_CACHE = 6;

/** Lay out one commit at row `i`, advancing `lanes`. Collects segments only when `segs` is given. */
function step(lanes: Lanes, c: GraphCommit, i: number, segs: Segment[] | null): { lane: number; width: number } {
  let lane = lanes.findIndex((l) => l?.oid === c.oid);
  if (lane < 0) {
    // A branch tip: nothing above points here yet, so take the first free column.
    lane = lanes.indexOf(null);
    if (lane < 0) lane = lanes.push(null) - 1;
  }
  let width = lane + 1;

  // Top half: every lane waiting for this commit converges on the node; the rest pass through.
  for (let k = 0; k < lanes.length; k++) {
    const l = lanes[k];
    if (!l) continue;
    const x2 = l.oid === c.oid ? lane : k;
    if (segs) segs.push({ x1: k, y1: 0, x2, y2: l.oid === c.oid ? 0.5 : 1, color: k, kin: l.kin, parent: l.oid });
    width = Math.max(width, k + 1, x2 + 1);
  }
  for (let k = 0; k < lanes.length; k++) if (lanes[k]?.oid === c.oid) lanes[k] = null;

  // Bottom half: the first parent continues in this lane; other parents reuse a lane already waiting
  // for them or open a new one. Parents outside the loaded page still get a line, so paging is seamless.
  const parents = c.parents;
  if (parents.length) {
    lanes[lane] = { oid: parents[0], kin: [i] };
    segs?.push({ x1: lane, y1: 0.5, x2: lane, y2: 1, color: lane, kin: [i], parent: parents[0] });
    for (let n = 1; n < parents.length; n++) {
      const p = parents[n];
      let k = lanes.findIndex((l) => l?.oid === p);
      if (k < 0) {
        k = lanes.indexOf(null);
        if (k < 0) k = lanes.push(null) - 1;
        lanes[k] = { oid: p, kin: [i] };
      } else {
        // A new array: rows already emitted keep the children they had.
        lanes[k] = { oid: p, kin: [...lanes[k]!.kin, i] };
      }
      segs?.push({ x1: lane, y1: 0.5, x2: k, y2: 1, color: k, kin: [i], parent: p });
      width = Math.max(width, k + 1);
    }
  }

  while (lanes.length && lanes[lanes.length - 1] === null) lanes.pop();
  return { lane, width };
}

export class GraphLayout {
  private lanes: Lanes = [];
  private laneOf: number[] = [];
  private widthOf: number[] = [];
  /** Lane state before row `n * CHUNK`. */
  private snaps: Lanes[] = [];
  private commits: GraphCommit[] = [];
  private cache = new Map<number, { end: number; rows: Segment[][] }>();
  /** Widest row so far, to size the graph column without scanning every row. */
  maxWidth = 1;

  get length() {
    return this.laneOf.length;
  }

  /** Lay out the next page of commits after the ones already added. */
  extend(page: GraphCommit[]) {
    for (const c of page) {
      const i = this.laneOf.length;
      if (i % CHUNK === 0) this.snaps.push(this.lanes.slice());
      const { lane, width } = step(this.lanes, c, i, null);
      this.laneOf.push(lane);
      this.widthOf.push(width);
      if (width > this.maxWidth) this.maxWidth = width;
      this.commits.push(c);
    }
  }

  lane(i: number): number {
    return this.laneOf[i] ?? 0;
  }

  width(i: number): number {
    return this.widthOf[i] ?? 1;
  }

  segments(i: number): Segment[] {
    if (i < 0 || i >= this.laneOf.length) return [];
    const chunk = Math.floor(i / CHUNK);
    const first = chunk * CHUNK;
    const end = Math.min(first + CHUNK, this.laneOf.length);
    let hit = this.cache.get(chunk);
    // The tail chunk grows as pages arrive, so an entry built for fewer rows is stale.
    if (hit && hit.end !== end) hit = undefined;
    if (hit) {
      // Most recently used goes last.
      this.cache.delete(chunk);
    } else {
      const lanes = this.snaps[chunk].slice();
      const rows: Segment[][] = [];
      for (let r = first; r < end; r++) {
        const segs: Segment[] = [];
        step(lanes, this.commits[r], r, segs);
        rows.push(segs);
      }
      hit = { end, rows };
      this.cache.delete(chunk);
      while (this.cache.size >= CHUNK_CACHE) this.cache.delete(this.cache.keys().next().value!);
    }
    this.cache.set(chunk, hit);
    return hit.rows[i - first];
  }

  row(i: number): GraphRow {
    return { lane: this.lane(i), segments: this.segments(i), width: this.width(i) };
  }
}

/** Lay out a whole list at once. The History view uses `GraphLayout` directly so pages are appended. */
export function layoutGraph(commits: GraphCommit[]): GraphRow[] {
  const g = new GraphLayout();
  g.extend(commits);
  return commits.map((_, i) => g.row(i));
}
