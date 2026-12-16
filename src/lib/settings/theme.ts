// Theme resolution lives outside the store so main.ts can apply it before the first paint.
export const THEMES = ['system', 'dark', 'light', 'carbon', 'mulberry', 'slate', 'neutral-modern', 'sage-plum'] as const;
export type Theme = (typeof THEMES)[number];

export function isTheme(v: unknown): v is Theme {
  return (THEMES as readonly unknown[]).includes(v);
}

/** The concrete theme for a setting, given whether the OS prefers light. */
export function resolveTheme(theme: Theme, osPrefersLight: boolean): Exclude<Theme, 'system'> {
  return theme === 'system' ? (osPrefersLight ? 'light' : 'dark') : theme;
}

let stopWatching: (() => void) | null = null;

/** Apply a theme to the document and, for `system`, keep following the OS setting. */
export function applyTheme(theme: Theme): void {
  stopWatching?.();
  stopWatching = null;
  const mq = typeof matchMedia === 'function' ? matchMedia('(prefers-color-scheme: light)') : null;
  const set = () => {
    document.documentElement.dataset.theme = resolveTheme(theme, mq?.matches ?? false);
  };
  set();
  if (theme === 'system' && mq) {
    mq.addEventListener('change', set);
    stopWatching = () => mq.removeEventListener('change', set);
  }
}
