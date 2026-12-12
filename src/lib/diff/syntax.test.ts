import { beforeAll, describe, expect, it } from 'vitest';
import { loadHighlighter } from './highlighter.svelte';
import { highlightHunk, highlightLines, htmlToLines, languageFor, overlay } from './syntax';

beforeAll(() => loadHighlighter());

describe('languageFor', () => {
  it('maps common extensions and special file names', () => {
    expect(languageFor('src/App.tsx')).toBe('typescript');
    expect(languageFor('a\\b\\main.rs')).toBe('rust');
    expect(languageFor('Dockerfile')).toBe('dockerfile');
    expect(languageFor('src/Foo.SVELTE')).toBe('xml');
    expect(languageFor('.bashrc')).toBe('bash');
  });

  it('returns null for unknown files', () => {
    expect(languageFor('LICENSE')).toBeNull();
    expect(languageFor('data.xyz')).toBeNull();
    expect(languageFor('.gitignore')).toBeNull();
  });
});

describe('htmlToLines', () => {
  it('decodes entities and splits on newlines', () => {
    expect(htmlToLines('a &lt; b\nc')).toEqual([[{ text: 'a < b', cls: '' }], [{ text: 'c', cls: '' }]]);
  });

  it('closes and reopens a span that crosses a newline', () => {
    const lines = htmlToLines('<span class="hljs-comment">/* a\nb */</span>x');
    expect(lines).toEqual([
      [{ text: '/* a', cls: 'hljs-comment' }],
      [{ text: 'b */', cls: 'hljs-comment' }, { text: 'x', cls: '' }],
    ]);
  });
});

describe('highlightLines', () => {
  it('colours keywords and keeps the text intact', () => {
    const out = highlightLines('javascript', ['const x = 1;', '// hi'])!;
    expect(out.map((l) => l.map((t) => t.text).join(''))).toEqual(['const x = 1;', '// hi']);
    expect(out[0][0]).toEqual({ text: 'const', cls: 'hljs-keyword' });
    expect(out[1][0].cls).toBe('hljs-comment');
  });

  it('carries a multi-line comment across lines', () => {
    const out = highlightLines('javascript', ['/* open', 'still comment', '*/ let a;'])!;
    expect(out[1][0].cls).toBe('hljs-comment');
  });
});

describe('highlightHunk', () => {
  it('gives every line its own text, old side for removals and new side for the rest', () => {
    const lines = [
      { kind: 'context', text: 'let a = 1;' },
      { kind: 'del', text: 'let b = 2;' },
      { kind: 'add', text: 'let b = 3;' },
      { kind: 'meta', text: '\\ No newline at end of file' },
    ];
    const out = highlightHunk('javascript', lines)!;
    expect(out.map((l) => l.map((t) => t.text).join(''))).toEqual(['let a = 1;', 'let b = 2;', 'let b = 3;', '']);
  });
});

describe('overlay', () => {
  it('splits tokens at changed-word boundaries', () => {
    const toks = [{ text: 'const', cls: 'k' }, { text: ' x', cls: '' }];
    const segs = [{ text: 'con', changed: false }, { text: 'st x', changed: true }];
    expect(overlay(toks, segs)).toEqual([
      { text: 'con', cls: 'k', changed: false },
      { text: 'st', cls: 'k', changed: true },
      { text: ' x', cls: '', changed: true },
    ]);
  });
});
