<script lang="ts">
  // The one progress bar (#524). The fill is moved, not resized: that needs no layout or paint,
  // and its round end keeps its shape. `pct` null: running, but without a percentage.
  import type { ClassValue } from 'svelte/elements';

  let {
    label,
    pct,
    class: size = 'bg-surface-2 h-2',
  }: { label: string; pct: number | null; class?: ClassValue } = $props();

  let last = 0;
  /** The next step or job starts at its own value instead of sliding back. */
  const back = $derived.by(() => {
    const before = last;
    last = pct ?? 0;
    return last < before;
  });
</script>

<div
  role="progressbar"
  aria-label={label}
  aria-valuemin={0}
  aria-valuemax={100}
  aria-valuenow={pct == null ? undefined : Math.round(pct)}
  class={['overflow-hidden rounded-full', size]}
>
  {#if pct == null}
    <div class="running bg-accent h-full w-1/3 rounded-full"></div>
  {:else}
    <div
      class={['bg-accent h-full rounded-full', !back && 'transition-transform']}
      style:transform="translateX({Math.min(100, Math.max(0, pct)) - 100}%)"
    ></div>
  {/if}
</div>

<style>
  .running {
    animation: running 1.6s ease-in-out infinite;
  }

  @keyframes running {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(300%);
    }
  }

  /* Still: a pale full bar, which no percentage looks like */
  @media (prefers-reduced-motion: reduce) {
    .running {
      width: 100%;
      opacity: 0.4;
      animation: none;
    }
  }
</style>
