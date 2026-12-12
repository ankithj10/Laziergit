// Syntax highlighting for the diff and blame views, built on highlight.js (loaded lazily, see engine.ts). Pure functions: the views get
// plain `{ text, cls }` tokens back and render them, so nothing here needs a DOM.
import type { Seg } from './words';

/** Set once the engine chunk has loaded; until then every highlight call answers `null` and the text stays plain. */
let engine: ((code: string, language: string) => string) | null = null;
export function setEngine(fn: (code: string, language: string) => string) {
  engine = fn;
}

const BY_EXT: Record<string, string> = {
  js: 'javascript', mjs: 'javascript', cjs: 'javascript', jsx: 'javascript',
  ts: 'typescript', mts: 'typescript', cts: 'typescript', tsx: 'typescript',
  json: 'json', jsonc: 'json', json5: 'json',
  html: 'xml', htm: 'xml', xml: 'xml', svg: 'xml', xaml: 'xml', csproj: 'xml', svelte: 'xml', vue: 'xml', plist: 'xml',
  css: 'css', scss: 'scss', sass: 'scss', less: 'less',
  py: 'python', pyw: 'python', pyi: 'python',
  rs: 'rust', go: 'go', java: 'java', kt: 'kotlin', kts: 'kotlin', swift: 'swift', dart: 'dart',
  c: 'c', h: 'c', cc: 'cpp', cpp: 'cpp', cxx: 'cpp', hpp: 'cpp', hh: 'cpp', hxx: 'cpp',
  cs: 'csharp', php: 'php', rb: 'ruby', rake: 'ruby', gemspec: 'ruby',
  sh: 'bash', bash: 'bash', zsh: 'bash',
  ps1: 'powershell', psm1: 'powershell', psd1: 'powershell',
  sql: 'sql', yml: 'yaml', yaml: 'yaml', md: 'markdown', markdown: 'markdown',
  toml: 'ini', ini: 'ini', cfg: 'ini', conf: 'ini', properties: 'ini',
  lua: 'lua', pl: 'perl', pm: 'perl', r: 'r', ex: 'elixir', exs: 'elixir', gql: 'graphql', graphql: 'graphql',
  mk: 'makefile',
};

const BY_NAME: Record<string, string> = {
  dockerfile: 'dockerfile',
  makefile: 'makefile',
  gemfile: 'ruby',
  rakefile: 'ruby',
  '.bashrc': 'bash',
  '.zshrc': 'bash',
  '.gitconfig': 'ini',
  '.editorconfig': 'ini',
};

/** Past this many characters the file is shown plain: highlighting runs on the UI thread. */
const MAX_CHARS = 300_000;

/** The highlight.js language for a path, or `null` when it is not one we know. */
export function languageFor(path: string): string | null {
  const name = (path.split(/[\\/]/).pop() ?? '').toLowerCase();
  if (BY_NAME[name]) return BY_NAME[name];
  const dot = name.lastIndexOf('.');
  return dot >= 0 ? (BY_EXT[name.slice(dot + 1)] ?? null) : null;
}

export interface Tok {
  text: string;
  /** highlight.js scope class (`hljs-keyword`, …) or empty for plain text. */
  cls: string;
}

const ENTITIES: Record<string, string> = { '&amp;': '&', '&lt;': '<', '&gt;': '>', '&quot;': '"', '&#x27;': "'", '&#39;': "'" };
const decode = (s: string) => s.replace(/&(?:amp|lt|gt|quot|#x27|#39);/g, (m) => ENTITIES[m]);

/**
 * Turn highlight.js HTML into tokens per line. Spans that cross a newline are closed and reopened so every
 * line is self-contained. Nested scopes keep only the innermost class.
 */
export function htmlToLines(html: string): Tok[][] {
  const lines: Tok[][] = [[]];
  const stack: string[] = [];
  const re = /<span class="([^"]*)">|<\/span>|([^<]+)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(html))) {
    if (m[1] !== undefined) stack.push(m[1].split(/\s+/)[0] ?? '');
    else if (m[2] === undefined) stack.pop();
    else {
      const cls = stack[stack.length - 1] ?? '';
      const parts = decode(m[2]).split('\n');
      parts.forEach((p, i) => {
        if (i > 0) lines.push([]);
        if (p) lines[lines.length - 1].push({ text: p, cls });
      });
    }
  }
  return lines;
}

/** Highlight `lines` as one document so multi-line strings and comments carry across lines. */
export function highlightLines(lang: string, lines: string[]): Tok[][] | null {
  const code = lines.join('\n');
  if (code.length > MAX_CHARS) return null;
  try {
    if (!engine) return null;
    const out = htmlToLines(engine(code, lang));
    while (out.length < lines.length) out.push([]);
    return out;
  } catch {
    return null;
  }
}

/**
 * Highlight a hunk. Removed lines are highlighted as part of the old text and added lines as part of the new
 * text, context lines take the new side. Returns one token list per hunk line, or `null` for an unknown language.
 */
export function highlightHunk(lang: string, lines: { kind: string; text: string }[]): Tok[][] | null {
  const oldIdx: number[] = [];
  const newIdx: number[] = [];
  lines.forEach((l, i) => {
    if (l.kind === 'meta') return;
    if (l.kind !== 'add') oldIdx.push(i);
    if (l.kind !== 'del') newIdx.push(i);
  });
  const o = highlightLines(lang, oldIdx.map((i) => lines[i].text));
  const n = highlightLines(lang, newIdx.map((i) => lines[i].text));
  if (!o || !n) return null;
  const out: Tok[][] = lines.map(() => []);
  oldIdx.forEach((i, k) => (out[i] = o[k]));
  // Context lines come from the new side, so this runs second.
  newIdx.forEach((i, k) => (out[i] = n[k]));
  return out;
}

export interface Piece extends Tok {
  changed: boolean;
}

/** Cut syntax tokens at the boundaries of the changed-word segments. */
export function overlay(toks: Tok[], segs: Seg[]): Piece[] {
  const out: Piece[] = [];
  let ti = 0;
  let to = 0;
  for (const s of segs) {
    let need = s.text.length;
    while (need > 0 && ti < toks.length) {
      const t = toks[ti];
      const take = Math.min(need, t.text.length - to);
      out.push({ text: t.text.slice(to, to + take), cls: t.cls, changed: s.changed });
      need -= take;
      to += take;
      if (to >= t.text.length) {
        ti++;
        to = 0;
      }
    }
  }
  return out;
}
