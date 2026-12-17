<script lang="ts">
  // The clip as a bar on a strip of the VOD around it, with a handle at its start and its end that
  // can be dragged with the mouse or moved with the arrow keys (#172). Ranges cut out by hand (#261)
  // are hatched blocks with a handle on each side; a block can be dragged as a whole.
  import { t } from '../i18n/index.svelte';
  import { formatTime } from '../vods/review';
  import { capturePointer } from '../pointer';

  let {
    start = $bindable(),
    end = $bindable(),
    removed = $bindable([]),
    original,
    length,
    invalid = false,
  }: {
    start: number;
    end: number;
    /** Ranges cut out by hand (#261), `[start, end]` in VOD seconds, sorted. */
    removed?: [number, number][];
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
  /** A cut being dragged: its index, which part, and for a move where it was grabbed. */
  let cutDrag = $state<{ i: number; part: 0 | 1 | 'move'; grab: number } | null>(null);
  /** Shortest cut, in seconds. */
  const MIN_CUT = 0.5;
  /** Length of a new cut, in seconds. */
  const NEW_CUT = 2;
  const PARTS = [0, 1] as const;
  const HATCH =
    'repeating-linear-gradient(135deg, transparent 0 4px, rgb(239 68 68 / 0.35) 4px 6px)';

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
    capturePointer(e.currentTarget as HTMLElement, e.pointerId);
    (e.currentTarget as HTMLElement).focus();
  }

  /** A press on the strip moves the nearer handle there and keeps dragging it. */
  function downOnStrip(e: PointerEvent) {
    e.preventDefault();
    const value = at(e.clientX);
    const edge = Math.abs(value - start) <= Math.abs(value - end) ? 'start' : 'end';
    dragging = edge;
    set(edge, value);
    capturePointer(strip, e.pointerId);
    strip?.querySelector<HTMLElement>(`[data-edge="${edge}"]`)?.focus();
  }

  /** Moves one side of cut `i`, or all of it, keeping it inside the clip and off its neighbours. */
  function setCut(i: number, part: 0 | 1 | 'move', value: number) {
    const r = removed[i];
    if (!r) return;
    const lo = removed[i - 1]?.[1] ?? start;
    const hi = removed[i + 1]?.[0] ?? end;
    let [a, b] = r;
    if (part === 0) a = Math.min(Math.max(lo, snap(value)), b - MIN_CUT);
    else if (part === 1) b = Math.max(Math.min(hi, snap(value)), a + MIN_CUT);
    else {
      const len = b - a;
      a = Math.min(Math.max(lo, snap(value)), hi - len);
      b = a + len;
    }
    removed = removed.map((x, k) => (k === i ? [a, b] : x));
  }

  /** A new cut in the middle of the free part of the clip, or none when there is no room. */
  function addCut() {
    const free: [number, number][] = [];
    let t0 = start;
    for (const [a, b] of removed) {
      free.push([t0, a]);
      t0 = b;
    }
    free.push([t0, end]);
    const room = free
      .filter(([a, b]) => b - a >= NEW_CUT + 1)
      .sort((x, y) => y[1] - y[0] - (x[1] - x[0]))[0];
    if (!room) return;
    const a = snap((room[0] + room[1] - NEW_CUT) / 2);
    removed = [...removed, [a, a + NEW_CUT] as [number, number]].sort((x, y) => x[0] - y[0]);
  }

  function deleteCut(i: number) {
    removed = removed.filter((_, k) => k !== i);
  }

  function downOnCut(i: number, part: 0 | 1 | 'move', e: PointerEvent) {
    e.preventDefault();
    e.stopPropagation();
    cutDrag = { i, part, grab: part === 'move' ? at(e.clientX) - (removed[i]?.[0] ?? 0) : 0 };
    capturePointer(strip, e.pointerId);
    (e.currentTarget as HTMLElement).focus();
  }

  function keyOnCut(i: number, part: 0 | 1, e: KeyboardEvent) {
    if (e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault();
      deleteCut(i);
      return;
    }
    const step = e.shiftKey ? 5 : 1;
    const moves: Record<string, number> = {
      ArrowLeft: -step,
      ArrowDown: -step,
      ArrowRight: step,
      ArrowUp: step,
    };
    if (!(e.key in moves)) return;
    e.preventDefault();
    setCut(i, part, (removed[i]?.[part] ?? 0) + (moves[e.key] ?? 0));
  }

  function move(e: PointerEvent) {
    if (cutDrag) setCut(cutDrag.i, cutDrag.part, at(e.clientX) - cutDrag.grab);
    else if (dragging) set(dragging, at(e.clientX));
  }

  function up() {
    dragging = null;
    cutDrag = null;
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
    {#each removed as [a, b], i (i)}
      <div
        class="bg-bg/70 border-danger absolute inset-y-1 cursor-grab border-y-2 border-dashed"
        style:left="{pct(a)}%"
        style:width="{pct(b) - pct(a)}%"
        style:background-image={HATCH}
        data-cut={i}
        role="presentation"
        onpointerdown={(e) => downOnCut(i, 'move', e)}
      ></div>
      {#each PARTS as part (part)}
        <div
          role="slider"
          tabindex="0"
          aria-label={t(part === 0 ? 'clips.cut.start' : 'clips.cut.end', { n: i + 1 })}
          aria-valuemin={part === 0 ? (removed[i - 1]?.[1] ?? start) : a + MIN_CUT}
          aria-valuemax={part === 0 ? b - MIN_CUT : (removed[i + 1]?.[0] ?? end)}
          aria-valuenow={part === 0 ? a : b}
          aria-valuetext={formatTime(part === 0 ? a : b)}
          class="bg-danger absolute inset-y-1 w-2 -translate-x-1/2 cursor-ew-resize rounded outline-offset-2"
          style:left="{pct(part === 0 ? a : b)}%"
          onpointerdown={(e) => downOnCut(i, part, e)}
          onkeydown={(e) => keyOnCut(i, part, e)}
        ></div>
      {/each}
    {/each}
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
  <div class="flex flex-wrap items-center gap-2 text-xs">
    <button type="button" class="btn-secondary px-2" onclick={addCut}>{t('clips.cut.add')}</button>
    {#each removed as [a, b], i (i)}
      <span class="bg-surface flex items-center gap-1 rounded px-2 py-0.5 font-mono tabular-nums">
        {formatTime(a)}–{formatTime(b)}
        <button
          type="button"
          class="text-fg-muted hover:text-danger"
          aria-label={t('clips.cut.delete', { n: i + 1 })}
          onclick={() => deleteCut(i)}
        >
          ×
        </button>
      </span>
    {/each}
  </div>
</div>
