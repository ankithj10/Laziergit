import { describe, expect, it } from 'vitest';
import { layoutGraph } from './graph';

const c = (oid: string, ...parents: string[]) => ({ oid, parents });

describe('layoutGraph', () => {
  it('keeps a linear history in one lane', () => {
    const rows = layoutGraph([c('c', 'b'), c('b', 'a'), c('a')]);
    expect(rows.map((r) => r.lane)).toEqual([0, 0, 0]);
    expect(rows.every((r) => r.width === 1)).toBe(true);
    // The root has an incoming line and no outgoing one.
    expect(rows[2].segments).toEqual([{ x1: 0, y1: 0, x2: 0, y2: 0.5, color: 0, kin: [1], parent: 'a' }]);
  });

  it('opens a lane for a merged branch and closes it at the fork point', () => {
    //   m        merge of a2 (side) into main
    //   |\
    //   | a2
    //   b |
    //   |/
    //   base
    const rows = layoutGraph([c('m', 'b', 'a2'), c('a2', 'base'), c('b', 'base'), c('base')]);
    expect(rows.map((r) => r.lane)).toEqual([0, 1, 0, 0]);
    expect(rows[0].segments).toContainEqual({ x1: 0, y1: 0.5, x2: 1, y2: 1, color: 1, kin: [0], parent: 'a2' });
    // At the fork point the side lane converges back into lane 0.
    expect(rows[3].segments).toContainEqual({ x1: 1, y1: 0, x2: 0, y2: 0.5, color: 1, kin: [1], parent: 'base' });
    expect(rows[3].width).toBe(2);
  });

  it('puts unrelated tips in free lanes', () => {
    const rows = layoutGraph([c('x', 'base'), c('y', 'base'), c('base')]);
    expect(rows.map((r) => r.lane)).toEqual([0, 1, 0]);
  });

  it('draws a line to a parent outside the loaded page', () => {
    const rows = layoutGraph([c('a', 'not-loaded')]);
    expect(rows[0].segments).toEqual([{ x1: 0, y1: 0.5, x2: 0, y2: 1, color: 0, kin: [0], parent: 'not-loaded' }]);
  });

  it('credits every child to the lane they share, but only from where they join', () => {
    //  x  y   both children of base
    const rows = layoutGraph([c('x', 'base'), c('y', 'base'), c('base')]);
    // Row 1 (y) is a tip in lane 1; lane 0 passes through carrying only x's link.
    expect(rows[1].segments).toContainEqual({ x1: 0, y1: 0, x2: 0, y2: 1, color: 0, kin: [0], parent: 'base' });
    // At base both links converge, each tagged with its own child.
    expect(rows[2].segments.map((s) => s.kin)).toEqual([[0], [1]]);
  });
});
