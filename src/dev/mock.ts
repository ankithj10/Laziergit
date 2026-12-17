// Dev-only fake backend so the UI can be designed and checked in a plain browser (`pnpm dev`, then open
// http://localhost:1420/?mock). Loaded only when import.meta.env.DEV and `?mock` are both set, so it never
// ships. Data is static and writes are no-ops that answer with the current status.
import { mockIPC } from '@tauri-apps/api/mocks';
import type { BranchEntry, CommitEntry, FileDiff, RepoStatus } from '../lib/ipc';
import { repo } from '../lib/stores/repo.svelte';
import { settings } from '../lib/settings/settings.svelte';

const ROOTS = ['C:/dev/lazier-git', 'C:/work/customer-portal-frontend', 'C:/dev/dotfiles'];
const CUR = 'feature/GIT-482-lane-routing-for-octopus-merges';
const NOW = Math.floor(Date.now() / 1000);
const H = 3600;

const PEOPLE = {
  me: ['Ankith', 'ankith@example.com'],
  mo: ['Mo Adeyemi', 'mo@example.com'],
  ana: ['Ana Ruiz', 'ana@example.com'],
  kei: ['Kei Tanaka', 'kei@example.com'],
} as const;

function commit(oid: string, subject: string, who: keyof typeof PEOPLE, age: number, parents: string[], refs: string[] = []): CommitEntry {
  const [author, email] = PEOPLE[who];
  return { oid: oid.padEnd(40, '0'), parents: parents.map((p) => p.padEnd(40, '0')), author, email, time: NOW - age, refs, subject };
}

// Newest first, topological: a feature branch, a fix branch off main, and a merged PR.
export const LOG: CommitEntry[] = [
  commit('a1f3c9e', 'wip: hover cards for commits', 'me', 0.2 * H, ['7be40d2'], [`HEAD -> ${CUR}`]),
  commit('7be40d2', 'feat(graph): route octopus merges onto reserved lanes', 'me', 3 * H, ['51d8e77']),
  commit('c93aa10', 'fix(git): normalise CRLF in patch builder', 'mo', 5 * H, ['0ac4f31'], ['fix/windows-paths-with-unicode-and-spaces-in-repo-root']),
  commit('51d8e77', 'refactor: extract LaneAllocator', 'me', 26 * H, ['e2907bb'], [`origin/${CUR}`]),
  commit('0ac4f31', 'fix(win): quote paths with spaces', 'mo', 28 * H, ['e2907bb']),
  commit('e2907bb', 'Merge pull request #212 from ui/command-palette', 'ana', 50 * H, ['3f7e05c', '9d1c6a4'], ['main', 'origin/main']),
  commit('9d1c6a4', 'feat(ui): fuzzy ranking for command palette', 'kei', 52 * H, ['b680d12'], ['ui/command-palette']),
  commit('3f7e05c', 'chore: bump tauri to 2.1', 'mo', 70 * H, ['b680d12']),
  commit('b680d12', 'feat(files): tree view with collapse-all', 'ana', 96 * H, ['28ce9f0']),
  commit('28ce9f0', 'fix: stage hunk off-by-one on CRLF files', 'mo', 98 * H, ['6a3b8e1']),
  commit('6a3b8e1', 'docs: keymap reference from lazygit', 'kei', 120 * H, ['f40d2a8']),
  commit('f40d2a8', 'feat: reflog-based undo / redo', 'ana', 144 * H, ['1bc9e73']),
  commit('1bc9e73', 'chore: changelog for v0.3.2', 'kei', 170 * H, ['d5a7014']),
  commit('d5a7014', 'release: v0.3.2', 'ana', 172 * H, ['88f21ce'], ['tag: v0.3.2']),
];
const OLD = ['feat: bisect panel', 'fix: keep selection after refresh', 'perf: virtualise long diffs', 'feat: stash list in side panel', 'chore: lint config', 'feat: line-level staging', 'fix: rename detection on Windows', 'feat: command log drawer', 'docs: architecture notes', 'feat: worktrees', 'fix: unicode paths in status', 'feat: interactive rebase board', 'test: integration fixtures', 'feat: blame view', 'chore: ci matrix', 'init: cargo workspace + svelte shell'];
// A linear tail below v0.3.2, ending in the root commit.
const OLD_IDS = OLD.map((_, i) => (i === 0 ? '88f21ce' : `0e${i.toString(16).padStart(2, '0')}aa`));
OLD.forEach((s, i) => LOG.push(commit(OLD_IDS[i], s, (['ana', 'kei', 'mo', 'me'] as const)[i % 4], (300 + i * 30) * H, i + 1 < OLD.length ? [OLD_IDS[i + 1]] : [])));

const BRANCHES: BranchEntry[] = [
  { name: CUR, remote: false, current: true, upstream: `origin/${CUR}`, ahead: 2, behind: 0, gone: false, subject: LOG[0].subject },
  { name: 'main', remote: false, current: false, upstream: 'origin/main', ahead: 0, behind: 0, gone: false, subject: 'Merge pull request #212 from ui/command-palette' },
  { name: 'develop', remote: false, current: false, upstream: 'origin/develop', ahead: 0, behind: 6, gone: false, subject: 'chore: sync develop' },
  { name: 'feature/GIT-511-blame-gutter-hover-cards', remote: false, current: false, upstream: null, ahead: 0, behind: 0, gone: false, subject: 'feat: blame gutter' },
  { name: 'feature/settings-sync', remote: false, current: false, upstream: 'origin/feature/settings-sync', ahead: 0, behind: 0, gone: true, subject: 'feat: settings sync' },
  { name: 'fix/windows-paths-with-unicode-and-spaces-in-repo-root', remote: false, current: false, upstream: 'origin/fix/windows-paths-with-unicode-and-spaces-in-repo-root', ahead: 1, behind: 3, gone: false, subject: LOG[2].subject },
  { name: 'ui/command-palette', remote: false, current: false, upstream: null, ahead: 0, behind: 0, gone: false, subject: LOG[6].subject },
  { name: 'release/0.3', remote: false, current: false, upstream: 'origin/release/0.3', ahead: 0, behind: 0, gone: false, subject: 'release: v0.3.2' },
  { name: 'dependabot/cargo/tauri-2.1.3', remote: false, current: false, upstream: null, ahead: 0, behind: 0, gone: false, subject: 'build(deps): bump tauri' },
  ...['main', CUR, 'develop', 'release/0.3'].map((n): BranchEntry => ({ name: `origin/${n}`, remote: true, current: false, upstream: null, ahead: 0, behind: 0, gone: false, subject: '' })),
];

function status(root: string): RepoStatus {
  const clean = root !== ROOTS[0];
  return {
    root,
    branch: clean ? { head: 'main', oid: LOG[5].oid, upstream: 'origin/main', ahead: 0, behind: 0 } : { head: CUR, oid: LOG[0].oid, upstream: `origin/${CUR}`, ahead: 2, behind: 0 },
    entries: clean
      ? []
      : [
          { path: 'src-tauri/src/git/lane.rs', orig_path: null, staged: 'modified', unstaged: 'modified', xy: 'MM', submodule: false },
          { path: 'src-tauri/src/git/graph.rs', orig_path: null, staged: 'modified', unstaged: null, xy: 'M.', submodule: false },
          { path: 'src/lib/ui/Graph.svelte', orig_path: null, staged: null, unstaged: 'modified', xy: '.M', submodule: false },
          { path: 'src/lib/ui/Palette.svelte', orig_path: null, staged: 'added', unstaged: null, xy: 'A.', submodule: false },
          { path: 'src/styles/old-theme.css', orig_path: null, staged: null, unstaged: 'deleted', xy: '.D', submodule: false },
          { path: 'notes/todo.md', orig_path: null, staged: null, unstaged: 'untracked', xy: '??', submodule: false },
        ],
    operation: null,
    step: null,
  };
}

const L = (kind: 'context' | 'add' | 'del', o: number | null, n: number | null, text: string) => ({ kind, old_no: o, new_no: n, text });
const DIFF: FileDiff = {
  path: 'src-tauri/src/git/lane.rs',
  binary: false,
  truncated: false,
  hunks: [
    { header: '@@ -42,6 +42,8 @@ impl LaneAllocator', lines: [L('context', 42, 42, '    pub fn assign(&mut self, commit: &Commit) -> Lane {'), L('context', 43, 43, '        if let Some(lane) = self.reserved.remove(&commit.id) {'), L('del', 44, null, '            return lane;'), L('add', null, 44, '            // reuse the reserved lane so first-parent chains stay straight'), L('add', null, 45, '            self.touch(lane);'), L('add', null, 46, '            return lane;'), L('context', 45, 47, '        }')] },
    { header: '@@ -104,4 +106,7 @@ fn next_free', lines: [L('context', 104, 106, '    fn next_free(&self, from: Lane) -> Lane {'), L('add', null, 107, '        // probe right first, then left; keeps merges visually balanced'), L('add', null, 108, '        (from + 1..=MAX_LANES).chain((0..from).rev())'), L('add', null, 109, '            .find(|l| !self.occupied.contains(l))'), L('add', null, 110, '            .unwrap_or(MAX_LANES)'), L('del', 105, null, '        self.occupied.iter().max().map_or(0, |m| m + 1)'), L('context', 106, 111, '    }')] },
  ],
};

export function install() {
  mockIPC(
    (cmd, args) => {
      const a = (args ?? {}) as Record<string, unknown>;
      const root = (a.root as string) ?? ROOTS[0];
      switch (cmd) {
        case 'open_repo':
          return status(a.path as string);
        case 'get_status':
          return status(root);
        case 'list_branches':
          return root === ROOTS[0] ? BRANCHES : BRANCHES.filter((b) => b.name === 'main' || b.remote).map((b) => ({ ...b, current: b.name === 'main' }));
        case 'list_orphan_branches':
          return [
            { name: 'feature/settings-sync', oid: LOG[2].oid, gone: true, unpushed: 0, subject: 'feat: settings sync', time: NOW - 30 * H },
            { name: 'feature/GIT-511-blame-gutter-hover-cards', oid: LOG[3].oid, gone: false, unpushed: 4, subject: 'feat: blame gutter', time: NOW - 52 * H },
            { name: 'ui/command-palette', oid: LOG[6].oid, gone: false, unpushed: 1, subject: LOG[6].subject, time: NOW - 200 * H },
            { name: 'develop', oid: LOG[5].oid, gone: false, unpushed: 0, subject: 'chore: sync develop', time: NOW - 900 * H },
          ];
        case 'log_page': {
          const q = ((a.search as string) ?? '').toLowerCase();
          // The mock has one linear history, so a branch filter shows the same commits.
          const list = q ? LOG.filter((c) => c.subject.toLowerCase().includes(q)) : LOG;
          return list.slice(a.skip as number, (a.skip as number) + (a.count as number));
        }
        case 'commit_files':
          return [{ path: 'src-tauri/src/git/lane.rs', status: 'M', additions: 38, deletions: 9 }, { path: 'src/lib/ui/Graph.svelte', status: 'M', additions: 12, deletions: 3 }, { path: 'src/lib/palette.ts', status: 'A', additions: 61, deletions: 0 }, { path: 'docs/keymap.md', status: 'D', additions: 0, deletions: 24 }];
        case 'commit_message': {
          const c = LOG.find((x) => x.oid === a.oid);
          return `${c?.subject ?? ''}\n\nOctopus merges get one lane per extra parent. The first parent keeps the base lane so the main line stays straight.`;
        }
        case 'get_diff':
          return DIFF;
        case 'list_stashes':
          return [{ index: 0, message: 'WIP on main: split diff renderer', time: NOW - 2 * H }, { index: 1, message: 'spike: canvas lanes', time: NOW - 72 * H }];
        case 'list_tags':
          return ['v0.3.2', 'v0.3.1', 'v0.3.0'].map((n, i) => ({ name: n, oid: LOG[13].oid, annotated: i === 0, subject: `release: ${n}` }));
        case 'list_remotes':
          return [{ name: 'origin', fetch_url: 'https://github.com/ankith/lazier-git.git', push_url: '' }, { name: 'upstream', fetch_url: 'git@github.com:lazier-git-app/lazier-git.git', push_url: '' }];
        case 'list_worktrees':
          return [{ path: ROOTS[0], head: LOG[0].oid, branch: CUR, current: true, locked: false, prunable: false }, { path: 'C:/dev/lazier-git-hotfix', head: LOG[5].oid, branch: 'release/0.3', current: false, locked: false, prunable: false }];
        case 'list_submodules':
          return [{ name: 'libgit-bindings', path: 'vendor/libgit-bindings', url: 'https://github.com/x/libgit-bindings', branch: null, oid: LOG[3].oid, state: 'clean', dirty: true, describe: 'v1.2.0' }];
        case 'repo_meta':
          return { git_version: '2.47.1' };
        case 'undo_state':
          return { undo: 'reword 7be40d2', redo: null };
        case 'bisect_state':
          return { active: false, current: null, current_subject: null, marks: [], remaining: null, steps: null, culprit: null };
        case 'config_layers':
          return { values: {}, sources: [], errors: [] };
        case 'list_custom_commands':
          return { user: [], repo: [], has_repo_file: false, repo_trusted: false, repo_digest: '', disabled_by_policy: false, errors: [] };
        case 'check_update':
          return { current: '0.4.0', latest: '0.5.0', available: true, can_install: true };
        case 'pr_cli_installed':
          return true;
        case 'pr_state':
          return [];
        case 'pr_waiting':
          return { repos: [], failed: false };
        case 'pr_body':
          return { description: 'Adds a chart to the dashboard.\n\n![chart](https://user-images.githubusercontent.com/mock/chart.png)\n\nThe threshold is configurable.', image_links: [] };
        case 'pull_request_details':
          return [];
        case 'list_pull_requests': {
          const pr = (number: number, title: string, head: string, author: string, over: object) => ({
            number, title, head, author, base: 'main', url: `https://github.com/ankith/lazier-git/pull/${number}`, state: 'OPEN', draft: false, fork: false,
            updated: new Date((NOW - (60 - number) * H) * 1000).toISOString(), description: 'Adds warning and severe levels to frost alerts, with a configurable threshold per station.', reviewers: [], review: '', checks: { passed: 6, failed: 0, running: 0 },
            conflicts: false, additions: 184, deletions: 32, files: 7, mine: false, review_requested: false, review_required: true, assigned: false, mentioned: false, ...over,
          });
          return { provider: 'github', items: [
            pr(57, 'Frost alerts: severity levels', 'feature/alerts', 'priya', { review_requested: true, reviewers: [{ name: 'ankith', status: 'pending', required: true }, { name: 'marcus', status: 'approved', required: false }] }),
            pr(55, 'Store readings in UTC', 'fix/timezone-drift', 'marcus', { review_requested: true, assigned: true, checks: { passed: 5, failed: 1, running: 0 } }),
            pr(58, 'Metric toggle in settings', 'feature/metric-toggle', 'ankith', { mine: true, checks: { passed: 3, failed: 0, running: 3 } }),
            pr(52, 'Cache station responses so the dashboard stays responsive on slow links', 'perf/response-cache', 'ankith', { mine: true, review: 'approved' }),
            pr(49, 'Release 0.2 notes', 'release/0.2', 'ankith', { mine: true, conflicts: true, review: 'changes' }),
            pr(41, 'Spike: radar tiles', 'spike/radar', 'rosa', { draft: true, fork: true, checks: null }),
          ] };
        }
        case 'hosting_info':
          return { provider: 'github', remote: 'origin', repo_url: 'https://github.com/ankith/lazier-git', prs_url: '', pr_create_url: '', branch_url: '' };
        case 'get_reflog':
          return LOG.slice(0, 8).map((c, i) => ({ index: i, oid: c.oid, message: `${i % 3 ? 'commit' : 'checkout'}: ${c.subject}`, time: c.time, kind: 'action' }));
        case 'plugin:event|listen':
          return 1;
        case 'run_shell':
          return { argv: [String(a.line)], code: 0, stdout: `(demo) ${a.line}`, stderr: '' };
        default:
          // Every other list_* answers empty; writes answer with the current status so the UI refreshes.
          if (cmd.startsWith('list_') || cmd === 'command_log') return [];
          return status(root);
      }
    },
    { shouldMockEvents: true },
  );
}

/** Open a few repositories as tabs so the shell has something to show. */
export async function openDemo() {
  const q = new URLSearchParams(location.search);
  if (q.has('empty')) return;
  for (const r of [...ROOTS].reverse()) await repo.open(r);
  // `&act=select,editmenu` etc. replays clicks so states can be screenshotted without a pointer.
  const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
  const click = (sel: string, i = 0) => document.querySelectorAll<HTMLElement>(sel)[i]?.click();
  const steps: Record<string, () => void> = {
    select: () => click('.cr', 1),
    editmenu: () => click('.qm button', 0),
    fixupmenu: () => click('.qm button', 1),
    rowmenu: () => document.querySelectorAll('.cr')[2]?.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 620, clientY: 260 })),
    branchmenu: () => click('.srow:not(.fold) .more', 4),
    switcher: () => click('.branchbtn'),
    cleanup: () => click('.side .broom'),
    side: () => click('.sidetog'),
    more: () => click('.tb-more'),
    file: () => click('.f .nm'),
    prson: () => settings.update({ showPrState: true }),
    prs: () => click('.prlist'),
    prcheckout: () => click('.peek .pri'),
  };
  for (const a of (q.get('act') ?? '').split(',').filter(Boolean)) {
    await wait(300);
    steps[a]?.();
  }
}
