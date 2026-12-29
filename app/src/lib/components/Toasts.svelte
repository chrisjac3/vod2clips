<script module lang="ts">
  /** The mounted areas. A modal dialog covers and silences the page behind it, so the clip editor
   *  has its own, and the last one on screen shows the toasts. */
  const areas = $state<symbol[]>([]);
</script>

<script lang="ts">
  import { Check } from '@lucide/svelte';
  import { onMount } from 'svelte';
  import { cubicOut } from 'svelte/easing';
  import type { TransitionConfig } from 'svelte/transition';

  import { still } from '../motion';
  import { toasts } from '../toast.svelte';

  const me = Symbol();
  onMount(() => {
    areas.push(me);
    return () => areas.splice(areas.indexOf(me), 1);
  });
  /** Down from the top edge, and back there. */
  function drop(_node: Element, { duration }: { duration: number }): TransitionConfig {
    if (still()) return { duration: 0 };
    return {
      duration,
      easing: cubicOut,
      css: (t, u) => `opacity: ${t}; transform: translateY(${u * -100}%)`,
    };
  }

  const mine = $derived(areas.at(-1) === me);
</script>

<!-- Always there, so that a new toast is announced; only the new one, not all of them again -->
<div
  role="status"
  aria-atomic="false"
  class="pointer-events-none fixed inset-x-0 top-2 z-50 flex flex-col items-center gap-2 px-4"
>
  {#if mine}
    {#each toasts.list as item (item.id)}
      <p
        in:drop={{ duration: 300 }}
        out:drop={{ duration: 150 }}
        onpointerenter={() => toasts.hold()}
        onpointerleave={() => toasts.release()}
        class="popup pointer-events-auto flex max-w-lg items-center gap-2 rounded-lg border px-4 py-2 text-sm break-words shadow-lg"
      >
        <Check size={16} class="text-success shrink-0" aria-hidden="true" />
        <span class="min-w-0">{item.text}</span>
      </p>
    {/each}
  {/if}
</div>
