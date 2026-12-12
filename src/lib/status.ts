import type { ChangeKind, StatusEntry } from './ipc/index';

export const glyph: Record<ChangeKind, string> = {
  modified: 'M',
  added: 'A',
  deleted: 'D',
  renamed: 'R',
  copied: 'C',
  type_changed: 'T',
  untracked: '?',
  conflicted: 'U',
};

export interface Groups {
  conflicted: StatusEntry[];
  staged: StatusEntry[];
  unstaged: StatusEntry[];
}

/** An entry with both index and worktree changes appears in both groups. */
export function group(entries: StatusEntry[]): Groups {
  const g: Groups = { conflicted: [], staged: [], unstaged: [] };
  for (const e of entries) {
    if (e.staged === 'conflicted' || e.unstaged === 'conflicted') g.conflicted.push(e);
    else {
      if (e.staged) g.staged.push(e);
      if (e.unstaged) g.unstaged.push(e);
    }
  }
  return g;
}

export function splitPath(path: string): { dir: string; name: string } {
  const i = path.lastIndexOf('/');
  return i < 0 ? { dir: '', name: path } : { dir: path.slice(0, i + 1), name: path.slice(i + 1) };
}
