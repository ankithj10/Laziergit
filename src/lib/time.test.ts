import { describe, expect, it } from 'vitest';
import { shortDate } from './time';

const now = Date.UTC(2026, 0, 31, 12) ;

describe('shortDate', () => {
  it('is relative for recent commits', () => {
    const s = now / 1000;
    expect(shortDate(s - 10, now)).toBe('just now');
    expect(shortDate(s - 300, now)).toBe('5m ago');
    expect(shortDate(s - 7200, now)).toBe('2h ago');
    expect(shortDate(s - 86400 * 3, now)).toBe('3d ago');
  });
  it('is absolute for old commits', () => {
    expect(shortDate(Date.UTC(2020, 4, 17) / 1000, now)).toBe('2020-05-17');
  });
});
