import {
  applyThemeColors,
  parseAuthorColors,
  parseBranchRules,
  parseThemeColors,
  type AuthorColors,
  type BranchRule,
  type ThemeToken,
} from './custom';
import { applyTheme, isTheme, type Theme } from './theme';

const KEY = 'lazier-git.settings';

/** Seconds between background fetches the settings offer. */
export const AUTO_FETCH_CHOICES = [60, 180, 300, 900];

/** The AI provider ids the backend can drive. */
export const AI_PROVIDERS = ['claude', 'codex', 'copilot'] as const;

export type DiffMode = 'unified' | 'split' | 'inline';
export type Density = 'comfortable' | 'compact';

export interface SettingsData {
  theme: Theme;
  /** Default lines of diff context for new sessions. */
  diffContext: number;
  diffIgnoreWhitespace: boolean;
  showCommandLog: boolean;
  diffMode: DiffMode;
  /** Wrap long diff lines instead of scrolling sideways. */
  wrapDiff: boolean;
  /** Highlight the words that changed inside modified lines. */
  wordDiff: boolean;
  /** Colour code by language in the diff and blame views. */
  syntaxHighlight: boolean;
  density: Density;
  /** Side panel sections that are shown, in order. */
  /** Editor preset id for "Open in editor" (see the backend's preset list). */
  editor: string;
  /** Experimental: let an AI provider's CLI draft commit messages. Off by default: it sends the staged diff to that provider. */
  aiCommit: boolean;
  /** Which AI provider CLI drafts them: `claude`, `codex` or `copilot`. */
  aiProvider: string;
  /** Ask the GitHub CLI for pull request status. Off by default: it runs an external program. */
  showPrState: boolean;
  /** Check for review requests in the background. Only applies while `showPrState` is on; no config file sets it. */
  prAutoRefresh: boolean;
  /** Show the images in pull request descriptions. */
  prImages: boolean;
  /** Fetch all remotes in the background (like lazygit's git.autoFetch). */
  autoFetch: boolean;
  /** Also fetch the open tabs that are not on screen. Only applies while `autoFetch` is on. */
  autoFetchAllTabs: boolean;
  /** Seconds between background fetches. */
  autoFetchInterval: number;
  themeColors: Partial<Record<ThemeToken, string>>;
  authorColors: AuthorColors;
  branchColors: BranchRule[];
}

export const DEFAULTS: SettingsData = {
  theme: 'system',
  diffContext: 3,
  diffIgnoreWhitespace: false,
  showCommandLog: true,
  diffMode: 'unified',
  wrapDiff: true,
  wordDiff: true,
  syntaxHighlight: true,
  density: 'comfortable',
  editor: 'default',
  aiCommit: false,
  aiProvider: 'claude',
  showPrState: false,
  prAutoRefresh: false,
  prImages: false,
  autoFetch: true,
  autoFetchAllTabs: false,
  autoFetchInterval: 60,
  themeColors: {},
  authorColors: {},
  branchColors: [],
};

export const CONTEXT_CHOICES = [0, 3, 10, 25];

const oneOf = <T extends string>(v: unknown, allowed: readonly T[]): v is T => typeof v === 'string' && (allowed as readonly string[]).includes(v);

/** Parse stored settings, falling back to defaults field by field so one bad value cannot break the rest. */
export function parseSettings(raw: string | null): SettingsData {
  const out: SettingsData = { ...DEFAULTS, themeColors: {}, authorColors: {}, branchColors: [] };
  if (!raw) return out;
  try {
    const v: Record<string, unknown> = JSON.parse(raw) ?? {};
    // Slate Sky was replaced by Slate; keep a saved choice of it working.
    const theme = v.theme === 'slate-sky' ? 'slate' : v.theme;
    if (isTheme(theme)) out.theme = theme;
    if (typeof v.diffContext === 'number' && CONTEXT_CHOICES.includes(v.diffContext)) out.diffContext = v.diffContext;
    if (typeof v.diffIgnoreWhitespace === 'boolean') out.diffIgnoreWhitespace = v.diffIgnoreWhitespace;
    if (typeof v.showCommandLog === 'boolean') out.showCommandLog = v.showCommandLog;
    if (oneOf(v.diffMode, ['unified', 'split', 'inline'] as const)) out.diffMode = v.diffMode;
    if (typeof v.wrapDiff === 'boolean') out.wrapDiff = v.wrapDiff;
    if (typeof v.wordDiff === 'boolean') out.wordDiff = v.wordDiff;
    if (typeof v.syntaxHighlight === 'boolean') out.syntaxHighlight = v.syntaxHighlight;
    if (oneOf(v.density, ['comfortable', 'compact'] as const)) out.density = v.density;
    if (typeof v.editor === 'string' && /^[a-z0-9+-]{1,30}$/.test(v.editor)) out.editor = v.editor;
    if (typeof v.aiCommit === 'boolean') out.aiCommit = v.aiCommit;
    if (oneOf(v.aiProvider, AI_PROVIDERS)) out.aiProvider = v.aiProvider;
    if (typeof v.showPrState === 'boolean') out.showPrState = v.showPrState;
    if (typeof v.prAutoRefresh === 'boolean') out.prAutoRefresh = v.prAutoRefresh;
    if (typeof v.prImages === 'boolean') out.prImages = v.prImages;
    if (typeof v.autoFetch === 'boolean') out.autoFetch = v.autoFetch;
    if (typeof v.autoFetchAllTabs === 'boolean') out.autoFetchAllTabs = v.autoFetchAllTabs;
    if (typeof v.autoFetchInterval === 'number' && AUTO_FETCH_CHOICES.includes(v.autoFetchInterval)) out.autoFetchInterval = v.autoFetchInterval;
    out.themeColors = parseThemeColors(v.themeColors);
    out.authorColors = parseAuthorColors(v.authorColors);
    out.branchColors = parseBranchRules(v.branchColors);
  } catch {
    /* corrupt storage: defaults */
  }
  return out;
}

function load(): SettingsData {
  try {
    return parseSettings(localStorage.getItem(KEY));
  } catch {
    return parseSettings(null);
  }
}

class Settings {
  /** What the user changed in the app (stored in the webview). */
  base = $state<SettingsData>(load());
  /** Values from layered TOML files; they win over `base`. See `gt_git::config_layers`. */
  layers = $state<{ values: Record<string, unknown>; sources: string[]; errors: string[] }>({ values: {}, sources: [], errors: [] });

  /** The settings in effect: stored choices with the file layers on top, validated field by field. */
  data = $derived(Object.keys(this.layers.values).length ? parseSettings(JSON.stringify({ ...this.base, ...this.layers.values })) : this.base);

  /** True when a config file sets this key, so the settings screen cannot change it. */
  locked(key: keyof SettingsData): boolean {
    return Object.hasOwn(this.layers.values, key);
  }

  /** Re-read the config files (on repo open and when the window regains focus). */
  setLayers(l: { values: Record<string, unknown>; sources: string[]; errors: string[] }) {
    this.layers = l;
    applyTheme(this.data.theme);
    applyThemeColors(this.data.themeColors);
    document.documentElement.dataset.density = this.data.density;
  }
  /** The settings screen replaces the main view while open. */
  open = $state(false);
  get theme() {
    return this.data.theme;
  }

  update(patch: Partial<SettingsData>) {
    // A config file wins, so a change to its keys would silently do nothing: drop it instead.
    patch = Object.fromEntries(Object.entries(patch).filter(([k]) => !this.locked(k as keyof SettingsData)));
    this.base = { ...this.base, ...patch };
    try {
      localStorage.setItem(KEY, JSON.stringify(this.base));
    } catch {
      /* settings then last for this session only */
    }
    if (patch.theme) applyTheme(this.data.theme);
    if (patch.themeColors) applyThemeColors(this.data.themeColors);
    if (patch.density) document.documentElement.dataset.density = this.data.density;
  }

  applyTheme() {
    applyTheme(this.data.theme);
    applyThemeColors(this.data.themeColors);
    document.documentElement.lang = 'en';
    document.documentElement.dataset.density = this.data.density;
  }
}

export const settings = new Settings();
