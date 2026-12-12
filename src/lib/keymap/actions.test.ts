import { describe, expect, it } from 'vitest';
import { dispatchKey, fuzzyScore, keyOf, registerAction } from './actions.svelte';

describe('fuzzyScore', () => {
  it('matches subsequences case-insensitively', () => {
    expect(fuzzyScore('ocr', 'Open command reference')).toBeGreaterThan(0);
    expect(fuzzyScore('zzz', 'Open repository')).toBe(-1);
  });
  it('ranks contiguous matches higher', () => {
    expect(fuzzyScore('open', 'Open repository')).toBeGreaterThan(fuzzyScore('open', 'Operate on nothing'));
  });
  it('empty query matches everything', () => {
    expect(fuzzyScore('', 'anything')).toBe(0);
  });
});

describe('keyOf', () => {
  const ev = (init: Partial<KeyboardEvent>) => init as KeyboardEvent;
  it('normalises chords with shift and lowercases the letter', () => {
    expect(keyOf(ev({ key: 'F', ctrlKey: true, shiftKey: true }))).toBe('ctrl+shift+f');
    expect(keyOf(ev({ key: 'Tab', ctrlKey: true, shiftKey: true }))).toBe('ctrl+shift+tab');
    expect(keyOf(ev({ key: 'k', ctrlKey: true }))).toBe('ctrl+k');
  });
  it('keeps plain shifted letters as the character', () => {
    expect(keyOf(ev({ key: 'P', shiftKey: true }))).toBe('P');
  });
});

describe('dispatchKey with panels', () => {
  const press = (key: string, ctx: string | null) => dispatchKey({ key, preventDefault() {} } as KeyboardEvent, ctx);

  it('runs the focused panel action before the global one, and falls back to global elsewhere', () => {
    const ran: string[] = [];
    const offs = [
      registerAction({ id: 't.global', title: 'g', keys: ['q'], run: () => void ran.push('global') }),
      registerAction({ id: 't.files', title: 'f', keys: ['q'], context: 'files', run: () => void ran.push('files') }),
      registerAction({ id: 't.commits', title: 'c', keys: ['w'], context: 'commits', run: () => void ran.push('commits') }),
    ];
    press('q', 'files');
    press('q', 'branches');
    press('q', null);
    expect(ran).toEqual(['files', 'global', 'global']);
    expect(press('w', 'files')).toBe(false);
    expect(press('w', 'commits')).toBe(true);
    offs.forEach((o) => o());
  });

  it('skips a panel action whose guard says no', () => {
    const ran: string[] = [];
    const off = [
      registerAction({ id: 't.a', title: 'a', keys: ['e'], context: 'files', enabled: () => false, run: () => void ran.push('a') }),
      registerAction({ id: 't.b', title: 'b', keys: ['e'], run: () => void ran.push('b') }),
    ];
    press('e', 'files');
    expect(ran).toEqual(['b']);
    off.forEach((o) => o());
  });
});
