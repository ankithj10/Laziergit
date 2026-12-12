<script lang="ts">
  import { layout as screen } from '../stores/layout.svelte';
  import { GAP, guidesFor, limitsFor, moveRect, PANELS, resizeRect, workspace, type Edge, type Guide, type PanelId, type Rect } from '../stores/workspace.svelte';

  const LABELS: Record<PanelId, string> = { branches: 'Branches', files: 'Files', commits: 'Commits', diff: 'Diff' };
  const EDGES: Edge[] = ['n', 's', 'e', 'w', 'ne', 'nw', 'se', 'sw'];

  let canvas = $state<HTMLDivElement>();
  let cw = $state(0);
  let ch = $state(0);
  let guides = $state<Guide[]>([]);

  export function start() {
    if (!screen.narrow) workspace.begin();
  }

  type Drag = { id: PanelId; edge: Edge | 'move'; x0: number; y0: number; from: Rect; last: Rect; uw: number; uh: number };
  let drag: Drag | null = null;
  let active = $state<PanelId | null>(null);

  function down(e: PointerEvent, id: PanelId, edge: Edge | 'move') {
    if (!canvas || e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    const cv = canvas.getBoundingClientRect();
    const from = workspace.layout[id];
    // Pointer travel in px becomes a fraction of (size + gap), the unit the layout is stored in.
    drag = { id, edge, x0: e.clientX, y0: e.clientY, from, last: from, uw: cv.width + GAP, uh: cv.height + GAP };
    active = id;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function move(e: PointerEvent) {
    if (!drag || !canvas) return;
    const cv = canvas.getBoundingClientRect();
    // Alt turns edge snapping off for free placement.
    const lim = limitsFor(cv.width, cv.height, !e.altKey);
    const dx = (e.clientX - drag.x0) / drag.uw;
    const dy = (e.clientY - drag.y0) / drag.uh;
    const others = workspace.others(drag.id);
    const r = drag.edge === 'move' ? moveRect(drag.from, dx, dy, others, lim, drag.last) : resizeRect(drag.from, drag.edge, dx, dy, others, lim);
    drag.last = r;
    workspace.set(drag.id, r);
    guides = e.altKey ? [] : guidesFor(r, others);
  }

  function up() {
    if (!drag) return;
    drag = null;
    active = null;
    guides = [];
    workspace.persist();
  }

  /** Arrow keys move the focused panel 10px; Shift+arrows resize it. */
  function key(e: KeyboardEvent, id: PanelId) {
    const d = ({ ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] } as Record<string, [number, number]>)[e.key];
    if (!d || !canvas) return;
    e.preventDefault();
    const lim = limitsFor(cw, ch, false);
    const dx = (d[0] * 10) / (cw + GAP);
    const dy = (d[1] * 10) / (ch + GAP);
    const r = workspace.layout[id];
    const others = workspace.others(id);
    workspace.set(id, e.shiftKey ? resizeRect(r, 'se', dx, dy, others, lim) : moveRect(r, dx, dy, others, lim));
    workspace.persist();
  }

  function onEsc(e: KeyboardEvent) {
    if (e.key === 'Escape' && workspace.editing) {
      e.stopPropagation();
      workspace.done();
    }
  }

  // Same formula as the panels in App.svelte, so frames sit exactly on top of them.
  const pos = (u: number) => `calc(${u} * (100% + ${GAP}px))`;
  const size = (u: number) => `calc(${u} * (100% + ${GAP}px) - ${GAP}px)`;
  const px = (u: number, total: number) => Math.round(u * (total + GAP) - GAP);
</script>

<svelte:window onkeydown={onEsc} />

<div class="canvas" class:editing={workspace.editing} bind:this={canvas} bind:clientWidth={cw} bind:clientHeight={ch}>
  {#if workspace.editing}
    {#each PANELS as id (id)}
      {@const r = workspace.layout[id]}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
      <div
        class="frame"
        class:active={active === id}
        role="application"
        aria-label="{LABELS[id]} panel: drag to move, arrow keys move, Shift+arrows resize"
        tabindex="0"
        style:left={pos(r.x)}
        style:top={pos(r.y)}
        style:width={size(r.w)}
        style:height={size(r.h)}
        onkeydown={(e) => key(e, id)}
        onpointermove={move}
        onpointerup={up}
        onpointercancel={up}
      >
        <div class="grip" role="presentation" onpointerdown={(e) => down(e, id, 'move')}>
          <span>{LABELS[id]}</span>
          <span class="dim mono">{px(r.w, cw)} × {px(r.h, ch)}</span>
        </div>
        {#each EDGES as edge}
          <div class="h {edge}" role="presentation" onpointerdown={(e) => down(e, id, edge)}></div>
        {/each}
      </div>
    {/each}
    {#each guides as g}
      {#if g.axis === 'x'}
        <div class="guide gx" style:left={g.end ? size(g.u) : pos(g.u)}></div>
      {:else}
        <div class="guide gy" style:top={g.end ? size(g.u) : pos(g.u)}></div>
      {/if}
    {/each}
    <div class="bar" role="toolbar" aria-label="Layout">
      <span>Drag a panel to move it, drag its edges to resize. Edges snap to neighbours; hold Alt to place freely.</span>
      <button onclick={() => workspace.reset()}>Reset layout</button>
      <button class="primary" onclick={() => workspace.done()}>Done</button>
    </div>
  {/if}
</div>

<style>
  /* Absolutely positioned so it never takes a grid cell: it only borrows the work-area cell as its box. */
  .canvas { grid-area: 2 / 1 / -1 / -1; position: absolute; inset: 0; pointer-events: none; z-index: 30; }
  .canvas.editing { pointer-events: auto; }
  .bar { pointer-events: auto; position: absolute; right: 8px; bottom: 6px; }
  .frame { position: absolute; box-sizing: border-box; border: 2px solid var(--amber-line); border-radius: 10px; background: color-mix(in srgb, var(--panel) 82%, var(--amber) 10%); backdrop-filter: blur(1px); outline: none; }
  .frame.active { border-color: var(--amber); background: color-mix(in srgb, var(--panel) 70%, var(--amber) 20%); z-index: 1; }
  .frame:focus-visible { border-color: var(--amber); }
  .grip { position: absolute; inset: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 4px; cursor: grab; font-weight: 600; color: var(--ink); touch-action: none; user-select: none; }
  .grip:active { cursor: grabbing; }
  .dim { color: var(--dim); font-weight: 400; font-size: 11px; }
  .guide { position: absolute; background: var(--amber); pointer-events: none; z-index: 2; opacity: .9; }
  .guide.gx { top: 0; bottom: 0; width: 1px; }
  .guide.gy { left: 0; right: 0; height: 1px; }
  .h { position: absolute; touch-action: none; z-index: 1; }
  .h.n, .h.s { left: 14px; right: 14px; height: 12px; cursor: ns-resize; }
  .h.e, .h.w { top: 14px; bottom: 14px; width: 12px; cursor: ew-resize; }
  .h.n { top: -7px; } .h.s { bottom: -7px; } .h.e { right: -7px; } .h.w { left: -7px; }
  .h.ne, .h.nw, .h.se, .h.sw { width: 14px; height: 14px; border-radius: 4px; background: var(--amber); }
  .h.ne { top: -7px; right: -7px; cursor: nesw-resize; } .h.sw { bottom: -7px; left: -7px; cursor: nesw-resize; }
  .h.nw { top: -7px; left: -7px; cursor: nwse-resize; } .h.se { bottom: -7px; right: -7px; cursor: nwse-resize; }
  .bar { display: flex; align-items: center; gap: 8px; padding: 6px 8px 6px 14px; border: 1px solid var(--line2); border-radius: 10px; background: var(--panel); box-shadow: var(--shadow); z-index: 3; }
  .bar span { color: var(--dim); }
  .bar button { height: 26px; padding: 0 11px; border: 1px solid var(--line2); border-radius: 7px; background: var(--panel2); font-weight: 500; }
  .bar button:hover { border-color: var(--line3); }
  .bar .primary { background: var(--amber); color: var(--on-amber); border-color: var(--amber); }
</style>
