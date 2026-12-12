import { describe, expect, it } from 'vitest';
import { HISTORY_CACHE_TABS, historyCache } from './historyCache';

const page = { commits: [], done: true, sig: '' };

describe('historyCache', () => {
  it('keeps only the most recently used tabs', () => {
    for (let i = 0; i <= HISTORY_CACHE_TABS; i++) historyCache.set(`r${i}`, page);
    expect(historyCache.size).toBe(HISTORY_CACHE_TABS);
    expect(historyCache.get('r0')).toBeUndefined();
    expect(historyCache.get(`r${HISTORY_CACHE_TABS}`)).toBeDefined();
  });
  it('forgets a closed tab and trims to the active one', () => {
    historyCache.set('a', page);
    historyCache.set('b', page);
    historyCache.delete('a');
    expect(historyCache.get('a')).toBeUndefined();
    historyCache.trim('b');
    expect(historyCache.size).toBe(1);
  });
});
