// User-supplied colours: custom theme tokens, author colours and branch colour rules.
// Everything is validated before it reaches the DOM so a hand-edited settings blob cannot inject CSS.

/** Design tokens a custom theme may override. */
export const THEME_TOKENS = ['bg', 'bg2', 'panel', 'panel2', 'line', 'ink', 'dim', 'faint', 'amber', 'green', 'red', 'cyan', 'violet', 'pink'] as const;
export type ThemeToken = (typeof THEME_TOKENS)[number];

const HEX = /^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
const FUNC = /^(?:rgb|rgba|hsl|hsla)\(\s*[\d.%\s,/-]+\)$/i;

export function isColor(v: unknown): v is string {
  return typeof v === 'string' && v.length <= 40 && (HEX.test(v) || FUNC.test(v));
}

export function isThemeToken(k: string): k is ThemeToken {
  return (THEME_TOKENS as readonly string[]).includes(k);
}

/** Keep only known tokens with valid colours. */
export function parseThemeColors(v: unknown): Partial<Record<ThemeToken, string>> {
  const out: Partial<Record<ThemeToken, string>> = {};
  if (v && typeof v === 'object') {
    for (const [k, c] of Object.entries(v)) if (isThemeToken(k) && isColor(c)) out[k] = c;
  }
  return out;
}

/** Author name or e-mail (lower-cased) to colour. */
export type AuthorColors = Record<string, string>;

export function parseAuthorColors(v: unknown): AuthorColors {
  const out: AuthorColors = {};
  if (v && typeof v === 'object') {
    for (const [k, c] of Object.entries(v)) {
      if (k.length > 0 && k.length <= 120 && isColor(c)) out[k.toLowerCase()] = c;
    }
  }
  return out;
}

export function authorColor(colors: AuthorColors, name: string, email: string): string | undefined {
  return colors[email.toLowerCase()] ?? colors[name.toLowerCase()];
}

export interface BranchRule {
  /** Glob: `*` matches within a path segment... or anything, here: any run of characters. */
  pattern: string;
  color: string;
}

export function parseBranchRules(v: unknown): BranchRule[] {
  if (!Array.isArray(v)) return [];
  return v
    .filter((r): r is BranchRule => !!r && typeof r.pattern === 'string' && r.pattern.length > 0 && r.pattern.length <= 100 && isColor(r.color))
    .slice(0, 30)
    .map((r) => ({ pattern: r.pattern, color: r.color }));
}

/** Compile a simple glob (`*` = anything) without ever handing user text to RegExp unescaped. */
export function globToRegExp(glob: string): RegExp {
  const body = glob
    .split('*')
    .map((p) => p.replace(/[.+?^${}()|[\]\\]/g, '\\$&'))
    .join('.*');
  return new RegExp(`^${body}$`, 'i');
}

/** First matching rule wins. */
export function branchColor(rules: BranchRule[], branch: string): string | undefined {
  return rules.find((r) => globToRegExp(r.pattern).test(branch))?.color;
}

/** Write (or clear) the overrides on the root element. */
export function applyThemeColors(colors: Partial<Record<ThemeToken, string>>, el: HTMLElement = document.documentElement): void {
  for (const t of THEME_TOKENS) {
    const v = colors[t];
    if (v && isColor(v)) el.style.setProperty(`--${t}`, v);
    else el.style.removeProperty(`--${t}`);
  }
}
