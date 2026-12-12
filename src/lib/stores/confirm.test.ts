import { afterEach, describe, expect, it, vi } from 'vitest';
import { confirmDialog } from './confirm.svelte';

afterEach(() => {
  confirmDialog.answer(false);
  vi.restoreAllMocks();
});

describe('confirm dialog keyboard safety', () => {
  it('ignores the keystroke that was already in flight when the dialog opened', () => {
    const inFlight = { timeStamp: performance.now() };
    void confirmDialog.ask('Nuke?', 'x', { danger: true });
    expect(confirmDialog.acceptsKey(inFlight)).toBe(false);
  });

  it('accepts a later keystroke', async () => {
    void confirmDialog.ask('Nuke?', 'x');
    await new Promise((r) => setTimeout(r, 5));
    expect(confirmDialog.acceptsKey({ timeStamp: performance.now() })).toBe(true);
  });

  it('never accepts auto-repeated keys', async () => {
    void confirmDialog.ask('Nuke?', 'x');
    await new Promise((r) => setTimeout(r, 5));
    expect(confirmDialog.acceptsKey({ timeStamp: performance.now(), repeat: true })).toBe(false);
  });

  it('accepts nothing when no dialog is open', () => {
    expect(confirmDialog.acceptsKey({ timeStamp: performance.now() + 1000 })).toBe(false);
  });

  it('answering resolves the promise', async () => {
    const p = confirmDialog.ask('t', 'b');
    confirmDialog.answer(true);
    await expect(p).resolves.toBe(true);
  });
});
