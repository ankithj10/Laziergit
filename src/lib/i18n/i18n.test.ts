import { describe, expect, it } from 'vitest';
import { en } from './en';
import { format } from './format';

describe('catalog', () => {
  it('no message is empty', () => {
    for (const [k, v] of Object.entries(en)) expect(v.trim(), k).not.toBe('');
  });
});

describe('format', () => {
  it('fills known placeholders and leaves unknown ones visible', () => {
    expect(format('Start {kind} on {app}', { kind: 'feature', app: 'LazierGit' })).toBe('Start feature on LazierGit');
    expect(format('Hi {who}', {})).toBe('Hi {who}');
    expect(format('#{number}', { number: 7 })).toBe('#7');
  });
});
