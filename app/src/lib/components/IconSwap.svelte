<script lang="ts">
  // Two icons on one spot, one of them visible (#527). Both stay mounted and CSS moves them, so
  // rapid toggling always ends on the right one and the first render does not move.
  import type { Component } from 'svelte';

  type Icon = Component<{ size?: number }>;

  let {
    on,
    icon: Off,
    iconOn: On,
    size = 14,
  }: { on: boolean; icon: Icon; iconOn: Icon; size?: number } = $props();
</script>

<span class="icon-swap" aria-hidden="true">
  <span data-shown={!on}><Off {size} /></span>
  <span data-shown={on}><On {size} /></span>
</span>
