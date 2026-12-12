/** Compact relative/absolute date for commit lists. `epochSeconds` is the author time. */
export function shortDate(epochSeconds: number, now: number = Date.now()): string {
  const diff = Math.max(0, now / 1000 - epochSeconds);
  if (diff < 60) return 'just now';
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}h ago`;
  if (diff < 86400 * 30) return `${Math.floor(diff / 86400)}d ago`;
  return new Date(epochSeconds * 1000).toISOString().slice(0, 10);
}
