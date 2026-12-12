<script lang="ts">
  import { splitName } from '../branchName';

  let { name, dir = true, tail = 13 }: { name: string; dir?: boolean; tail?: number } = $props();
  const s = $derived(splitName(name, { dir, tail }));
</script>

<!-- Middle truncation: the head shrinks with an ellipsis first, the tail only once the head is gone. -->
<span class="mid"><span class="h">{#if s.dir}<span class="d">{s.dir}</span>{/if}{s.head}</span>{#if s.tail}<span class="t">{s.tail}</span>{/if}</span>

<style>
  .mid { display: flex; min-width: 0; white-space: nowrap; }
  .h { overflow: hidden; text-overflow: ellipsis; min-width: 2ch; }
  .t { flex: none; max-width: calc(100% - 2ch); overflow: hidden; text-overflow: ellipsis; }
  .d { opacity: .62; }
</style>
