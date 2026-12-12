/** Commit graph layout for the History list.
 *
 * Commits arrive newest first in topological order (`git log --topo-order`). We walk them once, keeping
 * `lanes`: for each column, the oid that column is waiting for next. Each row records what to draw
 * between its top and bottom edge, so rows can be rendered (and paged in) independently. */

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

export function layoutGraph(commits: GraphCommit[]): GraphRow[] {
  /** For each column: the oid it waits for next, and the rows of the children heading there. */
  const lanes: ({ oid: string; kin: number[] } | null)[] = [];
  const rows: GraphRow[] = [];
  const known = new Set(commits.map((c) => c.oid));

  for (const [i, c] of commits.entries()) {
    const segments: Segment[] = [];
    let lane = lanes.findIndex((l) => l?.oid === c.oid);
    if (lane < 0) {
      // A branch tip: nothing above points here yet, so take the first free column.
      lane = lanes.indexOf(null);
      if (lane < 0) lane = lanes.push(null) - 1;
    }

    // Top half: every lane waiting for this commit converges on the node; the rest pass through.
    for (let k = 0; k < lanes.length; k++) {
      const l = lanes[k];
      if (!l) continue;
      if (l.oid === c.oid) segments.push({ x1: k, y1: 0, x2: lane, y2: 0.5, color: k, kin: l.kin, parent: l.oid });
      else segments.push({ x1: k, y1: 0, x2: k, y2: 1, color: k, kin: l.kin, parent: l.oid });
    }
    for (let k = 0; k < lanes.length; k++) if (lanes[k]?.oid === c.oid) lanes[k] = null;

    // Bottom half: the first parent continues in this lane; other parents reuse a lane already waiting
    // for them or open a new one. Parents outside the loaded page still get a line, so paging is seamless.
    const parents = c.parents;
    if (parents.length) {
      lanes[lane] = { oid: parents[0], kin: [i] };
      segments.push({ x1: lane, y1: 0.5, x2: lane, y2: 1, color: lane, kin: [i], parent: parents[0] });
      for (const p of parents.slice(1)) {
        let k = lanes.findIndex((l) => l?.oid === p);
        if (k < 0 || !known.has(p)) {
          k = lanes.indexOf(null);
          if (k < 0) k = lanes.push(null) - 1;
          lanes[k] = { oid: p, kin: [i] };
        } else {
          // A new array: rows already emitted keep the children they had.
          lanes[k] = { oid: p, kin: [...lanes[k]!.kin, i] };
        }
        segments.push({ x1: lane, y1: 0.5, x2: k, y2: 1, color: k, kin: [i], parent: p });
      }
    }

    while (lanes.length && lanes[lanes.length - 1] === null) lanes.pop();
    const width = Math.max(lane + 1, ...segments.map((s) => Math.max(s.x1, s.x2) + 1));
    rows.push({ lane, segments, width });
  }
  return rows;
}
