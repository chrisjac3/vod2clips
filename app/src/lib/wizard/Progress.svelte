<script lang="ts">
  import ProgressBar from '../components/ProgressBar.svelte';

  // `pct` null: indeterminate (a step without a percentage).
  let { label, pct }: { label: string; pct: number | null } = $props();
</script>

<div class="flex flex-col gap-1" aria-live="polite">
  <div class="text-fg-muted flex justify-between text-xs">
    <span>{label}</span>
    {#if pct != null}<span>{pct} %</span>{/if}
  </div>
  <ProgressBar {label} {pct} />
</div>
