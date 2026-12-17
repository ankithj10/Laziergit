import { ipc, type CommitFile } from '../ipc';

export interface CommitDetail {
  files: CommitFile[];
  /** The message below its subject line. */
  body: string;
}

/**
 * Most recent commits whose file list and message are kept. A commit's content never changes (rewriting one makes a
 * new oid), so entries cannot go stale; the bound only caps memory, at a few KB each.
 */
export const COMMIT_CACHE_SIZE = 40;

const done = new Map<string, CommitDetail>();
const inflight = new Map<string, Promise<CommitDetail>>();
const keyOf = (root: string, oid: string) => `${root}\0${oid}`;

export const commitCache = {
  /** Already loaded, for painting without waiting; refreshes the entry's recency. */
  peek(root: string, oid: string): CommitDetail | undefined {
    const k = keyOf(root, oid);
    const hit = done.get(k);
    if (hit) {
      done.delete(k);
      done.set(k, hit);
    }
    return hit;
  },
  /** Files and message of a commit: cached, or one shared in-flight load (so a prefetch is not repeated by a click). */
  load(root: string, oid: string): Promise<CommitDetail> {
    const k = keyOf(root, oid);
    const hit = this.peek(root, oid);
    if (hit) return Promise.resolve(hit);
    let p = inflight.get(k);
    if (!p) {
      p = Promise.all([ipc.commitFiles(root, oid), ipc.commitMessage(root, oid).catch(() => '')])
        .then(([files, msg]) => {
          const detail = { files, body: msg.split('\n').slice(1).join('\n').trim() };
          done.set(k, detail);
          while (done.size > COMMIT_CACHE_SIZE) done.delete(done.keys().next().value!);
          return detail;
        })
        .finally(() => inflight.delete(k));
      inflight.set(k, p);
    }
    return p;
  },
  /** Forget one tab's commits (it was closed). */
  dropRoot(root: string) {
    const prefix = `${root}\0`;
    for (const k of [...done.keys()]) if (k.startsWith(prefix)) done.delete(k);
  },
  clear: () => done.clear(),
};
