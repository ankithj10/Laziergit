<script lang="ts">
  /** Busy indicator: a filled and a hollow commit, borrowed from the logo, swinging around each other. */
  let { size = 15 }: { size?: number } = $props();

  // Small sizes get heavier strokes and bigger dots so they stay legible.
  const small = $derived(size <= 12);
</script>

<svg class="spinner" width={size} height={size} viewBox="0 0 24 24" stroke-width={small ? 2.6 : 2.25} aria-hidden="true">
  <g>
    <circle class="dot" cx="12" cy="4.5" r={small ? 4 : 3.6} />
    <circle cx="12" cy="19.5" r={small ? 2.9 : 2.7} />
    <path class="trail" d="M17.3 6.7A7.5 7.5 0 0 1 19.5 12M6.7 17.3A7.5 7.5 0 0 1 4.5 12" />
  </g>
</svg>

<style>
  .spinner { flex: none; overflow: visible; fill: none; stroke: currentColor; stroke-linecap: round; }
  .dot { fill: currentColor; stroke: none; }
  .trail { opacity: .4; }
  g { transform-origin: 12px 12px; animation: swing 1.5s cubic-bezier(.7, 0, .25, 1) infinite; }
  @keyframes swing { 50% { transform: rotate(180deg); } 100% { transform: rotate(360deg); } }
</style>
