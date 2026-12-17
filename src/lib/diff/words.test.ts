import { describe, expect, it } from 'vitest';
import type { DiffLine } from '../ipc';
import { formatBytes, inlineRows, intraLine, isImagePath, isSvgPath, mergeInline, splitRows, tokenize, wordDiff } from './words';

const text = (segs: { text: string }[]) => segs.map((s) => s.text).join('');
const changed = (segs: { text: string; changed: boolean }[]) => segs.filter((s) => s.changed).map((s) => s.text);

describe('wordDiff', () => {
  it('flags only the words that differ and keeps both lines intact', () => {
    const d = wordDiff('let total = price * qty;', 'let total = price * count;')!;
    expect(text(d.a)).toBe('let total = price * qty;');
    expect(text(d.b)).toBe('let total = price * count;');
    expect(changed(d.a)).toEqual(['qty']);
    expect(changed(d.b)).toEqual(['count']);
  });

  it('handles insertions and deletions at either end', () => {
    const d = wordDiff('foo(bar)', 'foo(bar, baz)')!;
    expect(changed(d.a)).toEqual([]);
    expect(changed(d.b).join('')).toBe(', baz');
  });

  it('gives up on unrelated lines instead of highlighting everything', () => {
    expect(wordDiff('completely different text here', 'xyzzy')).toBeNull();
    expect(wordDiff('', 'something')).toBeNull();
  });

  it('refuses very long lines rather than building a huge table', () => {
    const long = Array.from({ length: 500 }, (_, i) => `w${i}`).join(' ');
    expect(wordDiff(long, long + ' x')).toBeNull();
  });

  it('treats non-ASCII letters as word characters', () => {
    expect(tokenize('café über')).toEqual(['café', ' ', 'über']);
  });
});

describe('intraLine', () => {
  it('pairs a removed run with the added run that follows, line by line', () => {
    const m = intraLine([
      { kind: 'context', text: 'a' },
      { kind: 'del', text: 'x = 1;' },
      { kind: 'del', text: 'y = 2;' },
      { kind: 'add', text: 'x = 10;' },
      { kind: 'add', text: 'y = 20;' },
      { kind: 'add', text: 'z = 3;' },
    ]);
    expect([...m.keys()].sort()).toEqual([1, 2, 3, 4]);
    expect(changed(m.get(1)!)).toEqual(['1']);
    expect(changed(m.get(3)!)).toEqual(['10']);
    expect(m.has(5)).toBe(false);
  });

  it('ignores pure additions and pure removals', () => {
    expect(intraLine([{ kind: 'add', text: 'a' }, { kind: 'del', text: 'b' }]).size).toBe(0);
  });
});

describe('splitRows', () => {
  it('aligns removed and added runs and pads the shorter side', () => {
    const rows = splitRows([
      { kind: 'context' },
      { kind: 'del' },
      { kind: 'del' },
      { kind: 'add' },
      { kind: 'context' },
    ]);
    expect(rows).toEqual([
      { left: 0, right: 0 },
      { left: 1, right: 3 },
      { left: 2, right: null },
      { left: 4, right: 4 },
    ]);
  });

  it('puts a lone addition on the right and keeps the no-newline marker spanning', () => {
    expect(splitRows([{ kind: 'add' }, { kind: 'meta' }])).toEqual([
      { left: null, right: 0 },
      { left: 1, right: 1, meta: true },
    ]);
  });

  it('shows every line exactly once on its own side', () => {
    const kinds = ['context', 'del', 'add', 'add', 'del', 'context', 'add'] as const;
    const rows = splitRows(kinds.map((kind) => ({ kind })));
    const seen = rows.flatMap((r) => [r.left, r.right]).filter((x): x is number => x !== null);
    // Context rows reference the same index on both sides.
    const unique = new Set(seen);
    expect([...unique].sort()).toEqual(kinds.map((_, i) => i).sort());
  });
});

describe('inlineRows', () => {
  it('folds a word-diffed del/add pair into one row and leaves the rest alone', () => {
    const lines: DiffLine[] = [
      { kind: 'context', text: 'a' },
      { kind: 'del', text: 'x = 1;' },
      { kind: 'add', text: 'x = 10;' },
      { kind: 'add', text: 'z = 3;' },
      { kind: 'meta', text: '\\ No newline' },
    ].map((l) => ({ old_no: null, new_no: null, ...l })) as DiffLine[];
    const rows = inlineRows(lines, intraLine(lines));
    expect(rows).toEqual([
      { kind: 'ctx', line: 0 },
      { kind: 'chg', line: 2, old: 1 },
      { kind: 'add', line: 3 },
      { kind: 'meta', line: 4 },
    ]);
  });

  it('keeps unrelated del/add lines separate', () => {
    const lines = [{ kind: 'del', text: 'completely different text here' }, { kind: 'add', text: 'xyzzy' }] as DiffLine[];
    expect(inlineRows(lines, intraLine(lines)).map((r) => r.kind)).toEqual(['del', 'add']);
  });
});

describe('mergeInline', () => {
  it('shows removed then added words in place, unchanged text once', () => {
    const d = wordDiff('let total = price * qty;', 'let total = price * count;')!;
    const m = mergeInline(d.a, d.b);
    expect(m.map((p) => p.text).join('')).toBe('let total = price * qtycount;');
    expect(m.filter((p) => p.op === 'del').map((p) => p.text)).toEqual(['qty']);
    expect(m.filter((p) => p.op === 'add').map((p) => p.text)).toEqual(['count']);
  });

  it('handles an insertion on one side only', () => {
    const d = wordDiff('foo(bar)', 'foo(bar, baz)')!;
    const m = mergeInline(d.a, d.b);
    expect(m.filter((p) => p.op !== 'add').map((p) => p.text).join('')).toBe('foo(bar)');
    expect(m.filter((p) => p.op !== 'del').map((p) => p.text).join('')).toBe('foo(bar, baz)');
  });

  it('survives sides cut at different places (syntax tokens)', () => {
    const a = [{ text: 'ab', changed: false }, { text: 'cd', changed: false }, { text: 'X', changed: true }];
    const b = [{ text: 'abc', changed: false }, { text: 'd', changed: false }, { text: 'Y', changed: true }];
    const m = mergeInline(a, b);
    expect(m.filter((p) => p.op !== 'add').map((p) => p.text).join('')).toBe('abcdX');
    expect(m.filter((p) => p.op !== 'del').map((p) => p.text).join('')).toBe('abcdY');
  });
});

describe('helpers', () => {
  it('formats sizes', () => {
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(1536)).toBe('1.5 KB');
    expect(formatBytes(20 * 1024 * 1024)).toBe('20 MB');
  });
  it('recognises raster images only', () => {
    expect(isImagePath('a/b.PNG')).toBe(true);
    expect(isImagePath('x.svg')).toBe(false);
    expect(isImagePath('png')).toBe(false);
    expect(isSvgPath('a/Logo.SVG')).toBe(true);
    expect(isSvgPath('svg')).toBe(false);
    expect(isSvgPath('x.svgz')).toBe(false);
  });
});
