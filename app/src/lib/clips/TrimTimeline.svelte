<script lang="ts">
  // A timeline as in a video editor (#292): a ruler with the playhead, and tracks under it. The
  // video track shows the clip as a bar on a strip of the VOD around it, with a handle at its start
  // and its end that can be dragged or moved with the arrow keys (#172); ranges cut out by hand
  // (#261) are hatched blocks with a handle on each side, and a block can be dragged as a whole.
  // The subtitle track shows each part of the subtitles, the audio track the music and effects.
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
    playhead = $bindable(),
    chunks = [],
    music = '',
    sfx = [],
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
    /** VOD seconds. */
    playhead: number;
    /** The parts of the subtitles, in VOD seconds. */
    chunks?: { start: number; end: number; text: string }[];
    /** Name of the music shown on the audio track; empty for none. */
    music?: string;
    /** Sound effects, in VOD seconds. */
    sfx?: number[];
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
  let scroller: HTMLDivElement | undefined = $state();
  /** How many times wider than the view the timeline is. */
  let zoom = $state(1);
  let scrubbing = $state(false);

  /** A labelled tick every `tick` seconds, about ten to the view. */
  const tick = $derived(
    [1, 2, 5, 10, 15, 30, 60, 120, 300].find((n) => (to - from) / zoom / n <= 10) ?? 600,
  );
  const ticks = $derived(
    Array.from(
      { length: Math.max(0, Math.floor(to / tick) - Math.ceil(from / tick) + 1) },
      (_, i) => (Math.ceil(from / tick) + i) * tick,
    ),
  );
  const clock = (s: number) => {
    const m = Math.floor(s / 60);
    const ss = String(Math.floor(s % 60)).padStart(2, '0');
    return m >= 60
      ? `${Math.floor(m / 60)}:${String(m % 60).padStart(2, '0')}:${ss}`
      : `${m}:${ss}`;
  };

  function scrub(e: PointerEvent) {
    e.preventDefault();
    scrubbing = true;
    playhead = at(e.clientX);
    capturePointer(e.currentTarget as HTMLElement, e.pointerId);
  }

  function keyOnPlayhead(e: KeyboardEvent) {
    const step = e.shiftKey ? 5 : 0.5;
    const moves: Record<string, number> = { ArrowLeft: -step, ArrowRight: step };
    if (e.key === 'Home') playhead = start;
    else if (e.key === 'End') playhead = end;
    else if (e.key in moves)
      playhead = Math.min(Math.max(from, playhead + (moves[e.key] ?? 0)), to);
    else return;
    e.preventDefault();
  }

  // Zoomed in, the view follows the playhead.
  $effect(() => {
    const x = (pct(playhead) / 100) * (scroller?.scrollWidth ?? 0);
    if (!scroller || zoom === 1) return;
    if (x < scroller.scrollLeft || x > scroller.scrollLeft + scroller.clientWidth)
      scroller.scrollLeft = x - scroller.clientWidth / 4;
  });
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

  /** A new cut at the playhead, else in the middle of the largest free part; none without room. */
  function addCut() {
    const p = snap(playhead);
    const clear = (a: number, b: number) => removed.every(([x, y]) => b <= x || a >= y);
    if (p > start && p + NEW_CUT <= end && clear(p, p + NEW_CUT)) {
      removed = [...removed, [p, p + NEW_CUT] as [number, number]].sort((x, y) => x[0] - y[0]);
      return;
    }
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
    scrubbing = false;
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
    <label class="text-fg-muted ml-auto flex items-center gap-2">
      {t('clips.timeline.zoom')}
      <input type="range" min="1" max="8" step="0.5" class="w-24" bind:value={zoom} />
    </label>
  </div>
  <div class="border-line bg-surface-2 flex overflow-hidden rounded border text-xs">
    <div class="border-line text-fg-muted flex w-24 shrink-0 flex-col border-r" aria-hidden="true">
      <div class="border-line h-6 border-b"></div>
      <div class="border-line flex h-10 items-center border-b px-2">
        V1 · {t('clips.timeline.video')}
      </div>
      <div class="border-line flex h-6 items-center border-b px-2">
        T1 · {t('clips.timeline.text')}
      </div>
      <div class="flex h-6 items-center px-2">A1 · {t('clips.timeline.audio')}</div>
    </div>
    <div bind:this={scroller} class="min-w-0 flex-1 overflow-x-auto">
      <div class="relative" style:width="{zoom * 100}%">
        <div
          class="border-line relative h-6 cursor-text touch-none border-b select-none"
          onpointerdown={scrub}
          onpointermove={(e) => scrubbing && (playhead = at(e.clientX))}
          onpointerup={up}
          onpointercancel={up}
          role="presentation"
        >
          {#each ticks as s (s)}
            <span
              class="border-fg-muted/40 text-fg-muted absolute bottom-0 h-full border-l pl-1 font-mono text-[10px] tabular-nums"
              style:left="{pct(s)}%"
            >
              {clock(s)}
            </span>
          {/each}
        </div>
        <div
          bind:this={strip}
          class="border-line bg-surface relative h-10 touch-none border-b select-none"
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
        <div class="border-line relative h-6 border-b">
          {#each chunks as c, i (i)}
            <button
              type="button"
              class="bg-accent/25 hover:bg-accent/40 absolute inset-y-1 truncate rounded-sm px-1 text-left text-[10px]"
              style:left="{pct(c.start)}%"
              style:width="{Math.max(0.3, pct(c.end) - pct(c.start))}%"
              title={c.text}
              tabindex="-1"
              onclick={() => (playhead = c.start)}
            >
              {c.text}
            </button>
          {/each}
        </div>
        <div class="relative h-6">
          {#if music}
            <div
              class="bg-success/25 absolute inset-y-1 truncate rounded-sm px-1 text-[10px]"
              style:left="{pct(start)}%"
              style:width="{pct(end) - pct(start)}%"
            >
              ♪ {music}
            </div>
          {/if}
          {#each sfx as s, i (i)}
            <div
              class="bg-warning absolute top-1 bottom-1 w-1 -translate-x-1/2 rounded-sm"
              style:left="{pct(s)}%"
            ></div>
          {/each}
        </div>
        <div
          class="bg-danger pointer-events-none absolute top-0 bottom-0 w-px"
          style:left="{pct(playhead)}%"
        ></div>
        <div
          role="slider"
          tabindex="0"
          aria-label={t('clips.timeline.playhead')}
          aria-valuemin={from}
          aria-valuemax={to}
          aria-valuenow={playhead}
          aria-valuetext={formatTime(playhead)}
          class="bg-danger absolute top-0 h-3 w-3 -translate-x-1/2 cursor-ew-resize rounded-b outline-offset-2"
          style:left="{pct(playhead)}%"
          onpointerdown={scrub}
          onpointermove={(e) => scrubbing && (playhead = at(e.clientX))}
          onpointerup={up}
          onkeydown={keyOnPlayhead}
        ></div>
      </div>
    </div>
  </div>
</div>
