import { describe, expect, it } from 'vitest';
import { DEFAULT_LAYOUT, GAP, guidesFor, limitsFor, moveRect, overlaps, PANELS, parseLayout, resizeRect } from './workspace.svelte';

const lim = limitsFor(1800, 800);
const free = limitsFor(1800, 800, false);

describe('workspace layout', () => {
  it('default layout tiles without overlap', () => {
    for (let i = 0; i < PANELS.length; i++) for (let j = i + 1; j < PANELS.length; j++) expect(overlaps(DEFAULT_LAYOUT[PANELS[i]], DEFAULT_LAYOUT[PANELS[j]])).toBe(false);
  });
  it('moves by any amount and stays inside the work area', () => {
    const r = moveRect({ x: 0.1, y: 0.1, w: 0.3, h: 0.3 }, 0.123456, 0, [], free);
    expect(r.x).toBeCloseTo(0.223456);
    expect(moveRect({ x: 0.5, y: 0, w: 0.3, h: 0.3 }, 5, -5, [], free)).toMatchObject({ x: 0.7, y: 0 });
  });
  it('snaps an edge to a neighbour, leaving exactly the gap, and to the work-area edge', () => {
    const others = [{ x: 0.5, y: 0, w: 0.5, h: 1 }];
    const near = 4 / (1800 + GAP); // 4px short of touching in unit space
    const r = moveRect({ x: 0.1, y: 0.2, w: 0.3, h: 0.3 }, 0.1 - near, 0, others, lim);
    expect(r.x + r.w).toBeCloseTo(0.5);
    expect(moveRect({ x: 0.1, y: 0.2, w: 0.3, h: 0.3 }, -0.1 + near, 0, [], lim).x).toBe(0);
  });
  it('never overlaps: a blocked move slides along the free axis or stays', () => {
    const others = [{ x: 0.5, y: 0, w: 0.5, h: 0.5 }];
    const from = { x: 0.1, y: 0.6, w: 0.3, h: 0.3 };
    const r = moveRect(from, 0.4, -0.4, others, free, from);
    expect(overlaps(r, others[0])).toBe(false);
    const blocked = moveRect({ x: 0.1, y: 0.1, w: 0.3, h: 0.3 }, 0.3, 0, others, free, { x: 0.1, y: 0.1, w: 0.3, h: 0.3 });
    expect(overlaps(blocked, others[0])).toBe(false);
  });
  it('resizing stops at neighbours and at the minimum size', () => {
    const others = [{ x: 0.6, y: 0, w: 0.4, h: 1 }];
    expect(resizeRect({ x: 0, y: 0, w: 0.3, h: 0.3 }, 'e', 0.9, 0, others, free).w).toBeCloseTo(0.6);
    const small = resizeRect({ x: 0.2, y: 0, w: 0.3, h: 0.3 }, 'w', 0.5, 0, [], free);
    expect(small.w).toBeCloseTo(free.minW);
    expect(small.x + small.w).toBeCloseTo(0.5);
  });
  it('reports guides for aligned edges', () => {
    const g = guidesFor({ x: 0.2, y: 0, w: 0.3, h: 0.5 }, [{ x: 0, y: 0, w: 0.2, h: 1 }]);
    expect(g.some((x) => x.axis === 'x' && x.u === 0.2)).toBe(true);
  });
  it('parses stored layouts and rejects malformed or overlapping ones', () => {
    expect(parseLayout(JSON.stringify(DEFAULT_LAYOUT))).toEqual(DEFAULT_LAYOUT);
    expect(parseLayout(null)).toBeNull();
    expect(parseLayout('{{')).toBeNull();
    expect(parseLayout(JSON.stringify({ ...DEFAULT_LAYOUT, diff: DEFAULT_LAYOUT.commits }))).toBeNull();
    expect(parseLayout(JSON.stringify({ ...DEFAULT_LAYOUT, diff: { x: 0.9, y: 0, w: 0.5, h: 1 } }))).toBeNull();
  });
});
