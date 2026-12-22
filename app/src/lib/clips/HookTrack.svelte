<script lang="ts">
  // The hook as a block on its own track (#313): drag it to move it, drag its edges to change when
  // it starts and ends; the arrow keys do the same. Its height is changed in the monitor (#225).
  import { t } from '../i18n/index.svelte';
  import { capturePointer } from '../pointer';
  import { formatTime } from '../vods/review';
  import { hookInVod, hookSpan, moveHook, trimHook, type HookTimes } from './edit/hook';
  import { FRAME, snap } from './edit/segments';
  import { duration, toOutput, type Piece } from './edit/time';

  type Grip = 'start' | 'end' | 'move';

  let {
    text,
    times,
    kept,
    targets,
    tolerance,
    pct,
    at,
    ontimes,
  }: {
    text: string;
    times: HookTimes;
    /** The parts of the VOD the output plays. */
    kept: Piece[];
    /** VOD seconds the edges snap to. */
    targets: number[];
    /** How close an edge has to come to snap, in seconds. */
    tolerance: () => number;
    /** Place of a VOD second on the track. */
    pct: (seconds: number) => number;
    /** VOD second under the pointer. */
    at: (clientX: number) => number;
    ontimes: (times: HookTimes) => void;
  } = $props();

  let track: HTMLElement | undefined = $state();
  /** What is dragged, and how far into the hook it was taken, in output seconds. */
  let drag = $state.raw<{ grip: Grip; offset: number } | null>(null);

  const total = $derived(duration(kept));
  const span = $derived(hookSpan(times, total));
  const place = $derived(hookInVod(times, kept, total));

  const set = (grip: Grip, to: number) =>
    ontimes(grip === 'move' ? moveHook(times, to, total) : trimHook(times, grip, to, total));

  function down(grip: Grip, e: PointerEvent) {
    e.preventDefault();
    e.stopPropagation();
    drag = { grip, offset: grip === 'move' ? toOutput(kept, at(e.clientX)) - span[0] : 0 };
    capturePointer(track, e.pointerId);
    (e.currentTarget as HTMLElement).focus();
  }

  function dragged(e: PointerEvent) {
    if (!drag) return;
    const vod = at(e.clientX);
    const free = e.altKey || drag.grip === 'move';
    set(drag.grip, toOutput(kept, free ? vod : snap(vod, targets, tolerance())) - drag.offset);
  }

  function key(grip: Grip, e: KeyboardEvent) {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const by = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[e.key];
    if (!by) return;
    e.preventDefault(); // not the timeline's keys
    set(grip, span[grip === 'end' ? 1 : 0] + by * (e.shiftKey ? 1 : FRAME));
  }
</script>

<div
  bind:this={track}
  class="border-line relative h-6 touch-none border-b select-none"
  role="presentation"
  onpointermove={dragged}
  onpointerup={() => (drag = null)}
  onpointercancel={() => (drag = null)}
>
  {#if text && total > 0}
    <button
      type="button"
      class="bg-fg/15 hover:bg-fg/25 absolute inset-y-1 cursor-move truncate rounded-sm px-2 text-left text-[10px]"
      style:left="{pct(place[0])}%"
      style:width="{pct(place[1]) - pct(place[0])}%"
      aria-label={t('clips.hook.block', { from: formatTime(span[0]), to: formatTime(span[1]) })}
      title={text}
      onpointerdown={(e) => down('move', e)}
      onkeydown={(e) => key('move', e)}
    >
      {text}
    </button>
    {#each ['start', 'end'] as const as edge, side (edge)}
      <div
        role="slider"
        tabindex="0"
        aria-label={t(`clips.hook.${edge}`)}
        aria-valuemin={0}
        aria-valuemax={total}
        aria-valuenow={span[side]}
        aria-valuetext={formatTime(span[side] ?? 0)}
        class="bg-fg absolute inset-y-1 w-1 cursor-ew-resize rounded-sm outline-offset-2 {edge ===
        'end'
          ? '-translate-x-full'
          : ''} {drag?.grip === edge ? 'ring-accent ring-2' : ''}"
        style:left="{pct(place[side] ?? 0)}%"
        onpointerdown={(e) => down(edge, e)}
        onkeydown={(e) => key(edge, e)}
      ></div>
    {/each}
  {/if}
</div>
