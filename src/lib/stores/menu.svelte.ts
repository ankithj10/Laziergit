import type { IconName } from '../ui/icons';

/** One row of a popover menu. `run` may be async; the menu closes before it runs. */
export type MenuItem =
  | { label: string; icon?: IconName; kbd?: string; danger?: boolean; disabled?: boolean; title?: string; run: () => unknown }
  | { header: string }
  | { separator: true };

export interface MenuRequest {
  items: MenuItem[];
  /** Anchor element (menu opens below it, flipping when there is no room) or a pointer position. */
  at: HTMLElement | { x: number; y: number };
  /** Bold first line, e.g. the branch or commit the menu acts on. */
  title?: string;
  /** Wider menu with a filter field on top (branch switcher). */
  filter?: string;
  width?: number;
  /** Size to the longest row, within limits (repository switcher). */
  grow?: boolean;
}

/** The single open popover menu. Opening another replaces it, so menus never stack. */
class MenuStore {
  current = $state<MenuRequest | null>(null);
  open(req: MenuRequest) {
    this.current = req;
  }
  /** For menu buttons: a second click on the same anchor closes the menu. */
  toggle(req: MenuRequest) {
    this.current = this.current && this.current.at === req.at ? null : req;
  }
  close() {
    this.current = null;
  }
}

export const menu = new MenuStore();
