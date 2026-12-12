import { describe, expect, it } from 'vitest';
import { fromLazygitKey, importLazygitKeys, effectiveKeys, findConflict, formatKey, isModifierOnly, parseOverrides } from './bindings';

describe('parseOverrides', () => {
  it('keeps well-formed entries, including an empty list that disables an action', () => {
    expect(parseOverrides('{"undo":["u"],"redo":[]}')).toEqual({ undo: ['u'], redo: [] });
  });
  it('drops malformed data instead of trusting it', () => {
    expect(parseOverrides(null)).toEqual({});
    expect(parseOverrides('not json')).toEqual({});
    expect(parseOverrides('[1,2]')).toEqual({});
    expect(parseOverrides('{"a":"x","b":[1],"c":["ok"]}')).toEqual({ c: ['ok'] });
  });
  it('removes duplicate keys', () => {
    expect(parseOverrides('{"a":["x","x"]}')).toEqual({ a: ['x'] });
  });
});

describe('effectiveKeys', () => {
  it('uses the default unless overridden; an empty override disables', () => {
    expect(effectiveKeys('a', ['z'], {})).toEqual(['z']);
    expect(effectiveKeys('a', ['z'], { a: ['q'] })).toEqual(['q']);
    expect(effectiveKeys('a', ['z'], { a: [] })).toEqual([]);
  });
  it('does not treat inherited object keys as overrides', () => {
    expect(effectiveKeys('toString', ['x'], {})).toEqual(['x']);
  });
});

describe('findConflict', () => {
  const actions = [
    { id: 'a', title: 'A', keys: ['ctrl+k'] },
    { id: 'b', title: 'B', keys: ['z', 'Z'] },
  ];
  it('finds another action using the key', () => {
    expect(findConflict('z', 'a', actions)?.id).toBe('b');
  });
  it('ignores the action being edited and unused keys', () => {
    expect(findConflict('z', 'b', actions)).toBeNull();
    expect(findConflict('x', 'a', actions)).toBeNull();
  });
});

describe('formatKey / isModifierOnly', () => {
  it('formats chords and plain keys', () => {
    expect(formatKey('ctrl+shift+f')).toBe('Ctrl+Shift+F');
    expect(formatKey('ctrl+tab')).toBe('Ctrl+Tab');
    expect(formatKey('Z')).toBe('Z');
    expect(formatKey('arrowup')).toBe('↑');
  });
  it('recognises bare modifiers', () => {
    expect(isModifierOnly('Control')).toBe(true);
    expect(isModifierOnly('k')).toBe(false);
  });
});

describe('lazygit key import', () => {
  it('converts key syntax', () => {
    expect(fromLazygitKey('<c-r>')).toBe('ctrl+r');
    expect(fromLazygitKey('<a-x>')).toBe('alt+x');
    expect(fromLazygitKey('<ctrl+shift+up>')).toBe('ctrl+shift+arrowup');
    expect(fromLazygitKey('<esc>')).toBe('escape');
    expect(fromLazygitKey('<f5>')).toBe('f5');
    expect(fromLazygitKey('Z')).toBe('Z');
    expect(fromLazygitKey('<disabled>')).toBeNull();
    expect(fromLazygitKey('<bogus-r>')).toBeNull();
    expect(fromLazygitKey('<c-nonsense>')).toBeNull();
    expect(fromLazygitKey('ab')).toBeNull();
  });
  it('imports known actions and reports the rest', () => {
    const r = importLazygitKeys('{"undo":"<c-z>","redo":["Z","<disabled>"],"off":"<disabled>","nope":"x","bad":"<c-zz>"}', new Set(['undo', 'redo', 'off', 'bad']));
    expect(r.overrides).toEqual({ undo: ['ctrl+z'], redo: ['Z'], off: [] });
    expect(r.skipped).toEqual(['nope', 'bad']);
    expect(importLazygitKeys('[', new Set()).skipped.length).toBe(1);
  });
});

describe('formatKey with a plus key', () => {
  it('does not crash on +', () => {
    expect(formatKey('+')).toBe('+');
    expect(formatKey('ctrl++')).toBe('Ctrl++');
    expect(formatKey('_')).toBe('_');
  });
});

describe('findConflict across panels', () => {
  const acts = [
    { id: 'files.s', title: 'stash', keys: ['s'], context: 'files' },
    { id: 'commits.s', title: 'squash', keys: ['s'], context: 'commits' },
    { id: 'files.d', title: 'discard', keys: ['d'], context: 'files' },
    { id: 'global.s', title: 'global s', keys: ['s'] },
  ];
  it('only flags keys reused inside the same panel', () => {
    expect(findConflict('s', 'files.s', acts)).toBeNull();
    expect(findConflict('d', 'files.s', acts)?.id).toBe('files.d');
  });
});
