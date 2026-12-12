import { describe, expect, it } from 'vitest';
import { authorColor, branchColor, globToRegExp, isColor, parseAuthorColors, parseBranchRules, parseThemeColors } from './custom';

describe('colour validation', () => {
  it('accepts hex and functional colours only', () => {
    for (const ok of ['#fff', '#FFB224', '#ffb22480', 'rgb(1, 2, 3)', 'rgba(0,0,0,.5)', 'hsl(40 90% 50%)']) expect(isColor(ok), ok).toBe(true);
    for (const bad of ['red', 'url(http://x)', 'expression(alert(1))', '#ggg', 'rgb(1,2,3); background:red', 'var(--x)', '', 5, null]) {
      expect(isColor(bad), String(bad)).toBe(false);
    }
  });

  it('drops unknown tokens and bad values from a theme', () => {
    expect(parseThemeColors({ amber: '#fa0', evil: '#000', bg: 'url(x)', ink: 'rgb(1,2,3)' })).toEqual({ amber: '#fa0', ink: 'rgb(1,2,3)' });
    expect(parseThemeColors('nope')).toEqual({});
    expect(parseThemeColors(null)).toEqual({});
  });
});

describe('author colours', () => {
  const colors = parseAuthorColors({ 'Ada@Example.com': '#0f0', 'Grace Hopper': '#00f', bad: 'blue' });
  it('matches by e-mail first, then by name, ignoring case', () => {
    expect(authorColor(colors, 'Someone', 'ada@example.com')).toBe('#0f0');
    expect(authorColor(colors, 'grace hopper', 'g@x.org')).toBe('#00f');
    expect(authorColor(colors, 'Nobody', 'n@x.org')).toBeUndefined();
    expect(Object.keys(colors)).not.toContain('bad');
  });
});

describe('branch colour rules', () => {
  const rules = parseBranchRules([
    { pattern: 'release/*', color: '#f00' },
    { pattern: 'feature/*', color: '#0f0' },
    { pattern: 'main', color: 'not a colour' },
    { pattern: '', color: '#fff' },
  ]);
  it('keeps valid rules and applies the first match', () => {
    expect(rules).toHaveLength(2);
    expect(branchColor(rules, 'feature/login')).toBe('#0f0');
    expect(branchColor(rules, 'release/1.0')).toBe('#f00');
    expect(branchColor(rules, 'main')).toBeUndefined();
  });
  it('escapes regex syntax in patterns', () => {
    expect(globToRegExp('fix(1)+*').test('fix(1)+abc')).toBe(true);
    expect(globToRegExp('a.b').test('axb')).toBe(false);
    expect(() => globToRegExp('((((*[')).not.toThrow();
  });
});
