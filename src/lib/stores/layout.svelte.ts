/** Below this window width the side panel stops sharing the row and becomes a drawer over the work area.
 * Keep in step with the `@container app (max-width: 1000px)` rules. */
export const DRAWER_AT = 1000;

class LayoutStore {
  narrow = $state(typeof innerWidth === 'number' && innerWidth < DRAWER_AT);
  /** The side panel drawer is open (narrow windows only). */
  drawer = $state(false);
  /** The new-branch dialog is open. */
  newBranchOpen = $state(false);

  constructor() {
    if (typeof matchMedia !== 'function') return;
    const mq = matchMedia(`(max-width: ${DRAWER_AT - 0.02}px)`);
    mq.addEventListener('change', () => {
      this.narrow = mq.matches;
      this.drawer = false;
    });
  }

  /** Ctrl+B: open or close the drawer (narrow windows only; the side panel is always a panel otherwise). */
  toggleSide() {
    if (this.narrow) this.drawer = !this.drawer;
  }

  requestNewBranch() {
    this.newBranchOpen = true;
  }
}

export const layout = new LayoutStore();
