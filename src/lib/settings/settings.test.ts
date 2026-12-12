import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import { DEFAULTS, parseSettings } from './settings.svelte';
import { resolveTheme } from './theme';

describe('parseSettings', () => {
  it('returns defaults for missing or corrupt storage', () => {
    expect(parseSettings(null)).toEqual(DEFAULTS);
    expect(parseSettings('{{')).toEqual(DEFAULTS);
    expect(parseSettings('null')).toEqual(DEFAULTS);
  });
  it('keeps valid fields and replaces invalid ones individually', () => {
    const s = parseSettings('{"theme":"light","diffContext":7,"diffIgnoreWhitespace":true,"showCommandLog":"yes"}');
    expect(s.theme).toBe('light');
    expect(s.diffContext).toBe(DEFAULTS.diffContext);
    expect(s.diffIgnoreWhitespace).toBe(true);
    expect(s.showCommandLog).toBe(DEFAULTS.showCommandLog);
  });
});

describe('resolveTheme', () => {
  it('follows the OS only for system', () => {
    expect(resolveTheme('system', true)).toBe('light');
    expect(resolveTheme('system', false)).toBe('dark');
    expect(resolveTheme('dark', true)).toBe('dark');
    expect(resolveTheme('light', false)).toBe('light');
  });
});

// Guard the palettes: colours are tokens, so a bad edit there would silently hurt readability.
const tokens = readFileSync(new URL('../../styles/tokens.css', import.meta.url), 'utf-8');

function palette(block: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const m of block.matchAll(/--([a-z0-9-]+):\s*(#[0-9a-fA-F]{6})/g)) out[m[1]] = m[2];
  return out;
}

function luminance(hex: string): number {
  const ch = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * ch[0] + 0.7152 * ch[1] + 0.0722 * ch[2];
}

function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

describe('theme contrast', () => {
  const light = palette(tokens.slice(tokens.indexOf("[data-theme='light']")));
  const dark = palette(tokens.slice(0, tokens.indexOf("[data-theme='light']")));

  for (const [name, p] of [['dark', dark], ['light', light]] as const) {
    it(`${name}: text and accents are readable on the surfaces they sit on`, () => {
      for (const surface of ['bg', 'bg2', 'panel']) {
        expect(contrast(p.ink, p[surface]), `ink on ${surface}`).toBeGreaterThanOrEqual(7);
        expect(contrast(p.dim, p[surface]), `dim on ${surface}`).toBeGreaterThanOrEqual(4.5);
        for (const accent of ['amber', 'green', 'red', 'cyan', 'violet']) {
          expect(contrast(p[accent], p[surface]), `${accent} on ${surface}`).toBeGreaterThanOrEqual(4.5);
        }
      }
      expect(contrast(p['on-amber'], p.amber), 'primary button').toBeGreaterThanOrEqual(4.5);
      expect(contrast(p['on-green'], p.green), 'selected option').toBeGreaterThanOrEqual(4.5);
    });
  }

  it('light: placeholder text (faint) stays above 4.5:1 on every surface', () => {
    for (const s of ['bg', 'bg2', 'panel']) expect(contrast(light.faint, light[s]), s).toBeGreaterThanOrEqual(4.5);
  });
  it('dark: faint keeps the 3:1 floor used for decorative text', () => {
    expect(contrast(dark.faint, dark.bg)).toBeGreaterThanOrEqual(3);
  });
});

describe('config layers', () => {
  it('layer values win over stored choices and are validated', async () => {
    (globalThis as Record<string, unknown>).document = { documentElement: { dataset: {}, style: { setProperty() {}, removeProperty() {} } } };
    const { settings } = await import('./settings.svelte');
    settings.update({ density: 'comfortable' });
    settings.setLayers({ values: { density: 'compact', diffContext: 99999 }, sources: ['x'], errors: [] });
    expect(settings.data.density).toBe('compact');
    expect(settings.data.diffContext).toBe(DEFAULTS.diffContext);
    settings.update({ density: 'comfortable' });
    expect(settings.data.density).toBe('compact');
    settings.setLayers({ values: {}, sources: [], errors: [] });
    expect(settings.data.density).toBe('comfortable');
  });
});
