<script lang="ts">
  // The clip as a bar on a strip of the VOD around it, with a handle at its start and its end that
  // can be dragged with the mouse or moved with the arrow keys (#172).
  import { t } from '../i18n/index.svelte';
  import { formatTime } from '../vods/review';

  let {
    start = $bindable(),
    end = $bindable(),
    original,
    length,
    invalid = false,
  }: {
    start: number;
    end: number;
    /** The rendered clip; the strip shows `PAD` seconds of the VOD on each side of it. */
    original: { start: number; end: number };
    /** The source ends here (a Twitch clip, #237): the strip shows all of it and no more. */
    length?: number | undefined;
    /** The current times break a limit: the bar is shown in red. */
    invalid?: boolean;
  } = $props();

  const PAD = 30;
  /** Handles snap to this step, in seconds. */
  const STEP = 0.5;
  /** Shortest clip the handles allow; the limits from the settings are checked by the panel. */
  const MIN_GAP = 1;

  // The strip grows when the buttons or the text fields move an edge past it.
  const from = $derived(Math.max(0, Math.min(original.start - PAD, start)));
  const to = $derived(
    length === undefined ? Math.max(original.end + PAD, end) : Math.max(length, end),
  );
  const pct = (s: number) => ((s - from) / (to - from)) * 100;

  let strip: HTMLDivElement | undefined = $state();
  let dragging = $state<'start' | 'end' | null>(null);

  const snap = (s: number) => Math.round(s / STEP) * STEP;

  function set(edge: 'start' | 'end', value: number) {
    if (edge === 'start') start = Math.min(Math.max(0, snap(value)), end - MIN_GAP);
    else end = Math.min(Math.max(snap(value), start + MIN_GAP), length ?? Infinity);
  }

  function at(clientX: number): number {
    const rect = strip?.getBoundingClientRect();
    if (!rect || rect.width <= 0) return from;
    const x = Math.min(Math.max(clientX - rect.left, 0), rect.width);
    return from + (x / rect.width) * (to - from);
  }

  function down(edge: 'start' | 'end', e: PointerEvent) {
    e.preventDefault();
    e.stopPropagation();
    dragging = edge;
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
    (e.currentTarget as HTMLElement).focus();
  }

  /** A press on the strip moves the nearer handle there and keeps dragging it. */
  function downOnStrip(e: PointerEvent) {
    e.preventDefault();
    const value = at(e.clientX);
    const edge = Math.abs(value - start) <= Math.abs(value - end) ? 'start' : 'end';
    dragging = edge;
    set(edge, value);
    strip?.setPointerCapture?.(e.pointerId);
    strip?.querySelector<HTMLElement>(`[data-edge="${edge}"]`)?.focus();
  }

  function move(e: PointerEvent) {
    if (dragging) set(dragging, at(e.clientX));
  }

  function up() {
    dragging = null;
  }

  function key(edge: 'start' | 'end', e: KeyboardEvent) {
    const step = e.shiftKey ? 5 : 1;
    const value = edge === 'start' ? start : end;
    const moves: Record<string, number> = {
      ArrowLeft: -step,
      ArrowDown: -step,
      ArrowRight: step,
      ArrowUp: step,
      PageDown: -10,
      PageUp: 10,
    };
    if (!(e.key in moves)) return;
    e.preventDefault();
    set(edge, value + (moves[e.key] ?? 0));
  }

  const handles = $derived([
    {
      edge: 'start' as const,
      value: start,
      min: 0,
      max: end - MIN_GAP,
      label: t('clips.trim.start'),
    },
    { edge: 'end' as const, value: end, min: start + MIN_GAP, max: to, label: t('clips.trim.end') },
  ]);
</script>

<div class="flex flex-col gap-1">
  <div
    bind:this={strip}
    class="bg-surface relative h-10 touch-none rounded select-none"
    onpointerdown={downOnStrip}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={up}
    role="presentation"
  >
    <!-- Where the clip was before the change. -->
    <div
      class="border-fg-muted/40 absolute inset-y-2 rounded border border-dashed"
      style:left="{pct(original.start)}%"
      style:width="{pct(original.end) - pct(original.start)}%"
    ></div>
    <div
      class="absolute inset-y-1 rounded {invalid ? 'bg-danger/40' : 'bg-accent/40'}"
      style:left="{pct(start)}%"
      style:width="{pct(end) - pct(start)}%"
    ></div>
    {#each handles as h (h.edge)}
      <div
        role="slider"
        tabindex="0"
        data-edge={h.edge}
        aria-label={h.label}
        aria-valuemin={h.min}
        aria-valuemax={h.max}
        aria-valuenow={h.value}
        aria-valuetext={formatTime(h.value)}
        class="absolute inset-y-0 w-3 -translate-x-1/2 cursor-ew-resize rounded outline-offset-2 {invalid
          ? 'bg-danger'
          : 'bg-accent'} {dragging === h.edge ? 'ring-fg ring-2' : ''}"
        style:left="{pct(h.value)}%"
        onpointerdown={(e) => down(h.edge, e)}
        onkeydown={(e) => key(h.edge, e)}
      ></div>
    {/each}
  </div>
  <div class="text-fg-muted flex justify-between font-mono text-xs tabular-nums">
    <span>{formatTime(from)}</span>
    <span>{formatTime(to)}</span>
  </div>
</div>
