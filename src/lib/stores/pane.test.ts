import { beforeEach, describe, expect, it } from 'vitest';
import { pane, PIN_MS } from './pane.svelte';

let n = 0;
beforeEach(() => {
  pane.sync(`/fresh${n++}`, false, 0, 0);
  pane.hasFile = false;
  pane.hasCommit = false;
  pane.intent = 'commits';
});

describe('pane', () => {
  it('opens on changes when the tree is dirty, otherwise on commits', () => {
    pane.sync('/b', true, 0, 0);
    expect(pane.intent).toBe('files');
    pane.sync('/c', false, 0, 0);
    expect(pane.intent).toBe('commits');
  });

  it('never shows an empty panel when the other has content', () => {
    pane.intent = 'files';
    pane.hasCommit = true;
    expect(pane.active).toBe('commits');
    pane.hasFile = true;
    expect(pane.active).toBe('files');
    pane.intent = 'commits';
    pane.hasCommit = false;
    expect(pane.active).toBe('files');
  });

  it('falls back to commits when both are empty', () => {
    pane.intent = 'files';
    expect(pane.active).toBe('commits');
  });

  it('switches to commits when the last change goes away', () => {
    pane.sync(`/fresh${n - 1}`, true, 0, 1);
    pane.sync(`/fresh${n - 1}`, false, 0, 2);
    expect(pane.intent).toBe('commits');
  });

  it('switches to changes when a clean tree turns dirty', () => {
    pane.sync(`/fresh${n - 1}`, true, 0, 1);
    expect(pane.intent).toBe('files');
  });

  it('holds off while the user works in the commit list, then allows it', () => {
    pane.claim('commits', 100);
    pane.sync(`/fresh${n - 1}`, true, 0, 200);
    expect(pane.intent).toBe('commits');
    pane.sync(`/fresh${n - 1}`, false, 0, 300);
    pane.sync(`/fresh${n - 1}`, true, 0, 100 + PIN_MS + 1);
    expect(pane.intent).toBe('files');
  });

  it('forces changes when conflicts appear, even over a pin', () => {
    pane.claim('commits', 100);
    pane.sync(`/fresh${n - 1}`, true, 2, 150);
    expect(pane.intent).toBe('files');
  });
});
