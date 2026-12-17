// TEMPORARY, for trying the pull request list without `gh` or `az`. Delete this file and the
// `TEMP` lines in stores/pulls.svelte.ts when done.
import { ipc } from '../lib/ipc';
import type { PrInbox } from '../lib/ipc';

/** Made-up requests on real remote branches, so checkout and worktrees can be tried. */
export async function sampleInbox(root: string, state: string): Promise<PrInbox> {
  const info = await ipc.hostingInfo(root, null);
  const prefix = `${info.remote}/`;
  const heads = (await ipc.branches(root)).filter((b) => b.remote && b.name.startsWith(prefix)).map((b) => b.name.slice(prefix.length));
  const path = info.provider === 'azure' ? 'pullrequest' : 'pull';
  const parts = [
    { review_requested: true, checks: { passed: 6, failed: 0, running: 0 } },
    { mine: true, review: 'approved', checks: { passed: 3, failed: 0, running: 3 } },
    { assigned: true, mentioned: true, checks: { passed: 5, failed: 1, running: 0 } },
    { draft: true },
  ];
  // At least one of each kind, reusing branches when there are few.
  const rows = state === 'open' && heads.length ? Array.from({ length: Math.max(4, Math.min(8, heads.length)) }, (_, i) => heads[i % heads.length]) : [];
  const items = rows.map((head, i) => ({
    number: i + 1, title: `Sample: ${head}`, url: `${info.repo_url}/${path}/${i + 1}`, state: 'OPEN', draft: false, author: 'sample',
    head, base: 'main', fork: false, updated: new Date(Date.now() - i * 3_600_000).toISOString(),
    description: 'Made-up pull request for testing. Its page does not exist on the host.', reviewers: [], review: '', checks: null,
    conflicts: false, additions: null, deletions: null, files: null, mine: false, review_requested: false, review_required: true, assigned: false, mentioned: false,
    ...parts[i % parts.length],
  }));
  return { provider: info.provider, items };
}
