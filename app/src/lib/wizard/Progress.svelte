<script lang="ts">
  // `pct` null: indeterminate (a step without a percentage).
  let { label, pct }: { label: string; pct: number | null } = $props();
</script>

<div class="flex flex-col gap-1" aria-live="polite">
  <div class="text-fg-muted flex justify-between text-xs">
    <span>{label}</span>
    {#if pct != null}<span>{pct} %</span>{/if}
  </div>
  <div
    role="progressbar"
    aria-label={label}
    aria-valuemin={0}
    aria-valuemax={100}
    aria-valuenow={pct ?? undefined}
    class="bg-surface-2 h-2 overflow-hidden rounded-full"
  >
    <div
      class="bg-accent h-full rounded-full transition-[width] motion-reduce:transition-none {pct ==
      null
        ? 'w-1/3 animate-pulse'
        : ''}"
      style:width={pct == null ? undefined : `${pct}%`}
    ></div>
  </div>
</div>
