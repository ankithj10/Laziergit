<script lang="ts">
  import { ICONS, type IconName } from './icons';

  let { name, size = 15, class: cls = '' }: { name: IconName; size?: number; class?: string } = $props();
</script>

<!-- Trusted static markup from icons.ts, never user input. -->
<svg class="ic {cls}" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">{@html ICONS[name]}</svg>

<style>
  .ic { flex: none; fill: none; stroke: currentColor; stroke-width: 1.75; stroke-linecap: round; stroke-linejoin: round; }
</style>
