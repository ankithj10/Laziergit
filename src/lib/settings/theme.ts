// Theme resolution lives outside the store so main.ts can apply it before the first paint.
export type Theme = 'system' | 'dark' | 'light';

export const THEMES: Theme[] = ['system', 'dark', 'light'];

export function isTheme(v: unknown): v is Theme {
  return v === 'system' || v === 'dark' || v === 'light';
}

/** The concrete theme for a setting, given whether the OS prefers light. */
export function resolveTheme(theme: Theme, osPrefersLight: boolean): 'dark' | 'light' {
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
