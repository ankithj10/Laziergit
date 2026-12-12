import { setEngine } from './syntax';

/** Reactive flag the views read, so their highlighted text appears once the engine chunk has loaded. */
export const highlighter = $state({ ready: false });
let loading: Promise<void> | null = null;

/** Load highlight.js on first use. Safe to call repeatedly. */
export function loadHighlighter(): Promise<void> {
  loading ??= import('./engine').then((m) => {
    setEngine(m.highlightHtml);
    highlighter.ready = true;
  });
  return loading;
}
