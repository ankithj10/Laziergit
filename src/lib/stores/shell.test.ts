import { beforeEach, describe, expect, it, vi } from 'vitest';

const { runShell, cancelOp, refresh, refreshLog } = vi.hoisted(() => ({
  runShell: vi.fn(),
  cancelOp: vi.fn(async () => {}),
  refresh: vi.fn(async () => {}),
  refreshLog: vi.fn(async () => {}),
}));

vi.mock('../ipc', () => ({
  ipc: { runShell, cancelOp },
  errorMessage: (e: unknown) => String((e as { kind?: string })?.kind ?? e),
}));
vi.mock('./repo.svelte', () => ({ repo: { root: '/r', refresh, refreshLog } }));

import { shell } from './shell.svelte';

beforeEach(() => {
  shell.entries = [];
  shell.history = [];
  shell.running = false;
  shell.open = false;
  vi.clearAllMocks();
});

describe('shell', () => {
  it('is hidden until toggled, and asks for focus only when opening', () => {
    expect(shell.open).toBe(false);
    shell.toggle();
    expect([shell.open, shell.focusRev]).toEqual([true, 1]);
    shell.toggle();
    expect([shell.open, shell.focusRev]).toEqual([false, 1]);
  });

  it('records output and refreshes the repository afterwards', async () => {
    runShell.mockResolvedValue({ argv: ['ls'], code: 0, stdout: 'a\nb\n', stderr: '' });
    await shell.run('  ls  ');
    expect(runShell).toHaveBeenCalledWith('/r', 'ls');
    expect(shell.entries).toEqual([{ line: 'ls', code: 0, out: 'a\nb' }]);
    expect(refresh).toHaveBeenCalled();
    expect(refreshLog).toHaveBeenCalled();
  });

  it('shows a cancelled command without an exit code', async () => {
    runShell.mockRejectedValue({ kind: 'Cancelled' });
    await shell.run('sleep 9');
    expect(shell.entries[0]).toEqual({ line: 'sleep 9', code: null, out: 'cancelled' });
    expect(shell.running).toBe(false);
  });

  it('ignores blank lines and keeps a de-duplicated history to step through', async () => {
    runShell.mockResolvedValue({ argv: [], code: 0, stdout: '', stderr: '' });
    await shell.run('   ');
    expect(runShell).not.toHaveBeenCalled();
    await shell.run('a');
    await shell.run('b');
    await shell.run('a');
    expect(shell.history).toEqual(['b', 'a']);
    expect(shell.step(-1)).toBe('a');
    expect(shell.step(-1)).toBe('b');
    expect(shell.step(-1)).toBe('b');
    expect(shell.step(1)).toBe('a');
    expect(shell.step(1)).toBe('');
  });
});
