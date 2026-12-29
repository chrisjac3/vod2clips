<script lang="ts">
  // A timeline as in a video editor (#292): a ruler with the playhead, and tracks under it. The
  // video track shows the clip as segments on a strip of the VOD around it (#301): split at the
  // playhead, select and delete segments, drag their edges or move them with the arrow keys; the
  // outer edges are the clip's start and end (#172). Ranges cut out (#261) show as hatched gaps.
  // The subtitle track (`SubtitleTrack`) shows each part of the subtitles, `AudioTrack` the
  // music and effects.
  import type { ReviewClip, ReviewWord } from '../api';
  import { t } from '../i18n/index.svelte';
  import { formatTime } from '../vods/review';
  import { capturePointer } from '../pointer';
  import AudioTrack from './AudioTrack.svelte';
  import HookTrack from './HookTrack.svelte';
  import SubtitleTrack from './SubtitleTrack.svelte';
  import type { HookTimes } from './edit/hook';
  import type { Piece } from './edit/time';
  import type { Waveform } from './edit/waveform';
  import { grabFrame, ThumbMaker, thumbStep, thumbTimes } from './edit/thumbs';
  import { untrack } from 'svelte';
  import { SvelteMap } from 'svelte/reactivity';
  import { fit, maxZoom, tickLabel, tickStep, ticksIn, visible, zoomScroll } from './edit/view';
  import {
    FRAME,
    looksOf,
    MIN_SEGMENT,
    remove,
    segments,
    setIn,
    setOut,
    snap,
    split,
    trim,
    type LookStep,
    type SegmentEdit,
  } from './edit/segments';
  import { tooltip } from '../components/tooltip';

  let {
    start = $bindable(),
    end = $bindable(),
    removed = $bindable([]),
    splits = $bindable([]),
    looks = $bindable([]),
    selected = $bindable([]),
    marks = [],
    original,
    length,
    invalid = false,
    playhead = $bindable(),
    hook = '',
    hookTimes = { start: null, end: null },
    onhook = () => {},
    kept = [],
    pauses = [],
    onpauses = () => {},
    chunks = [],
    onwords = () => {},
    onopen = () => {},
    music = '',
    musicOffset = null,
    ducking = true,
    onoffset = () => {},
    effects = [],
    oneffects = () => {},
    wave = null,
    chat = null,
    preview = null,
  }: {
    start: number;
    end: number;
    /** Ranges cut out by hand (#261), `[start, end]` in VOD seconds, sorted. */
    removed?: [number, number][];
    /** Split points without a gap (#301). */
    splits?: number[];
    /** The layouts chosen for the segments (#309). */
    looks?: LookStep[];
    /** Selected segments, by index; a change of their number clears it. */
    selected?: number[];
    /** Word starts and ends, in VOD seconds: edges snap to them. */
    marks?: number[];
    /** The rendered clip; the strip shows `PAD` seconds of the VOD on each side of it. */
    original: { start: number; end: number };
    /** The source ends here (a Twitch clip, #237): the strip shows all of it and no more. */
    length?: number | undefined;
    /** The current times break a limit: the bar is shown in red. */
    invalid?: boolean;
    /** VOD seconds. */
    playhead: number;
    /** The hook's text; empty shows none on its track (#313). */
    hook?: string;
    hookTimes?: HookTimes;
    onhook?: (times: HookTimes) => void;
    /** The parts of the VOD the output plays: without the cuts and planned pause cuts. */
    kept?: Piece[];
    /** The words by the part of the subtitles they are shown in. */
    chunks?: ReviewWord[][];
    /** Pauses the core cuts out unless they are kept (#315), and the decision on some of them. */
    pauses?: Piece[];
    onpauses?: (pauses: Piece[], cut: boolean) => void;
    /** The words with a time moved on the subtitle track (#312). */
    onwords?: (words: ReviewWord[]) => void;
    /** A word was clicked there, by index. */
    onopen?: (word: number) => void;
    /** Name of the music shown on the audio track; empty for none. */
    music?: string;
    /** Seconds into the track where it starts (#314); null when it cannot be chosen. */
    musicOffset?: number | null;
    /** The music is lowered under speech. */
    ducking?: boolean;
    onoffset?: (offset: number) => void;
    /** Sound effects; their times count from `start`. */
    effects?: ReviewClip['sfx'];
    oneffects?: (effects: ReviewClip['sfx']) => void;
    /** The source's sound as peaks, once the preview is loaded (#304). */
    wave?: Waveform | null;
    /** Chat messages per second from VOD second `from` (#304). */
    chat?: { from: number; counts: number[] } | null;
    /** The loaded preview, for thumbnails on the video track (#304). */
    preview?: { src: string; offset: number } | null;
  } = $props();

  const PAD = 30;
  /** How close an edge has to come to a target to snap to it, in screen pixels. */
  const SNAP_PX = 6;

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
  /** The view's width and scroll position, in pixels (#302). */
  let viewWidth = $state(0);
  let scrollLeft = $state(0);
  /** Up to frame level: at least 100 px per second. */
  const zoomMax = $derived(maxZoom(to - from, viewWidth));

  /** The seconds in view, a little wider so nothing pops in at the edges. */
  const shown = $derived.by(() => {
    const [a, b] = visible(from, to, zoom, scrollLeft, viewWidth);
    const pad = (b - a) * 0.25;
    return [a - pad, b + pad] as const;
  });
  const inView = (a: number, b: number) => b >= shown[0] && a <= shown[1];
  /** A labelled tick every `tick` seconds, about ten to the view; only the ones in view. */
  const tick = $derived(tickStep((to - from) / zoom));
  const ticks = $derived(
    ticksIn(Math.max(from, shown[0]), Math.min(to, shown[1]), tick).filter((s) => s >= from),
  );

  function setZoom(next: number, x = viewWidth / 2) {
    const z = Math.min(Math.max(1, next), zoomMax);
    if (!scroller || z === zoom) return;
    const left = zoomScroll(zoom, z, x, scroller.scrollLeft, viewWidth);
    zoom = z;
    // The content is wider once the new width is laid out
    requestAnimationFrame(() => {
      if (scroller) scroller.scrollLeft = left;
    });
  }

  function fitClip() {
    const f = fit(start, end, from, to, viewWidth, zoomMax);
    zoom = f.zoom;
    requestAnimationFrame(() => {
      if (scroller) scroller.scrollLeft = f.scrollLeft;
    });
  }

  /** Ctrl+wheel zooms around the pointer; the wheel (also with Shift) scrolls sideways. */
  function wheel(node: HTMLElement) {
    const onWheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.metaKey) {
        e.preventDefault();
        setZoom(zoom * Math.exp(-e.deltaY * 0.002), e.clientX - node.getBoundingClientRect().left);
      } else if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
        e.preventDefault();
        node.scrollLeft += e.deltaY;
      }
    };
    const onResize =
      typeof ResizeObserver === 'undefined'
        ? null
        : new ResizeObserver(() => (viewWidth = node.clientWidth));
    onResize?.observe(node);
    viewWidth = node.clientWidth;
    node.addEventListener('wheel', onWheel, { passive: false });
    return () => {
      node.removeEventListener('wheel', onWheel);
      onResize?.disconnect();
    };
  }

  function scrub(e: PointerEvent) {
    e.preventDefault();
    scrubbing = true;
    playhead = at(e.clientX);
    capturePointer(e.currentTarget as HTMLElement, e.pointerId);
  }

  // Zoomed in, the view follows the playhead.
  $effect(() => {
    const x = (pct(playhead) / 100) * (scroller?.scrollWidth ?? 0);
    if (!scroller || zoom === 1) return;
    if (x < scroller.scrollLeft || x > scroller.scrollLeft + scroller.clientWidth)
      scroller.scrollLeft = x - scroller.clientWidth / 4;
  });

  // The clip as segments (#301): split, select, delete, trim; stored as start, end and cuts.
  const model = $derived<SegmentEdit>({ start, end, removed, splits, looks });
  const segs = $derived(segments(model));
  function apply(e: SegmentEdit) {
    ({ start, end, removed, splits } = e);
    looks = e.looks ?? [];
  }
  const segLooks = $derived(looksOf(model));
  const count = $derived(segs.length);
  $effect(() => {
    void count;
    selected = [];
  });
  const HATCH =
    'repeating-linear-gradient(135deg, transparent 0 4px, rgb(239 68 68 / 0.35) 4px 6px)';

  function at(clientX: number): number {
    const rect = strip?.getBoundingClientRect();
    if (!rect || rect.width <= 0) return from;
    const x = Math.min(Math.max(clientX - rect.left, 0), rect.width);
    return from + (x / rect.width) * (to - from);
  }

  /** Seconds that `SNAP_PX` pixels stand for. */
  function tolerance(): number {
    const width = strip?.getBoundingClientRect().width ?? 0;
    return width > 0 ? (SNAP_PX / width) * (to - from) : 0;
  }

  /** An edge being dragged: segment and side. */
  let drag = $state<{ i: number; side: 0 | 1 } | null>(null);

  function moveEdge(i: number, side: 0 | 1, value: number, free: boolean) {
    const own = segs[i]?.[side];
    const targets = [playhead, ...segs.flat(), ...marks].filter((t) => t !== own);
    const v = free ? value : snap(value, targets, tolerance());
    apply(trim(model, i, side, v, [from, to]));
  }

  function downOnEdge(i: number, side: 0 | 1, e: PointerEvent) {
    e.preventDefault();
    e.stopPropagation();
    drag = { i, side };
    capturePointer(strip, e.pointerId);
    (e.currentTarget as HTMLElement).focus();
  }

  function keyOnEdge(i: number, side: 0 | 1, e: KeyboardEvent) {
    const step = e.shiftKey ? 1 : FRAME;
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
    moveEdge(i, side, (segs[i]?.[side] ?? 0) + (moves[e.key] ?? 0), true);
  }

  function select(i: number, add: boolean) {
    if (!add) selected = [i];
    else selected = selected.includes(i) ? selected.filter((k) => k !== i) : [...selected, i];
  }

  /** The pause picked on the track, by its start; the buttons act on it, else on all pauses. */
  let pause = $state<number | null>(null);
  const picked = $derived(pauses.filter(([a]) => a === pause));
  const asked = $derived(picked.length ? picked : pauses);
  const askedLength = $derived(
    asked.reduce((n, [a, b]) => n + Math.min(b, end) - Math.max(a, start), 0).toFixed(1),
  );

  function decide(cut: boolean) {
    onpauses(asked, cut);
    pause = null;
  }

  function splitHere() {
    apply(split(model, playhead));
  }

  function deleteSelected() {
    if (selected.length) apply(remove(model, selected));
  }

  // Thumbnails (#304): grabbed from a hidden copy of the preview, for the visible range only.
  const thumbs = new SvelteMap<number, HTMLCanvasElement>();
  let maker: ThumbMaker<HTMLVideoElement, HTMLCanvasElement> | null = null;
  $effect(() => {
    thumbs.clear();
    maker = null;
    if (!preview) return;
    const video = document.createElement('video');
    video.muted = true;
    video.preload = 'auto';
    video.src = preview.src;
    maker = new ThumbMaker(video, preview.offset, grabFrame, (at, image) => thumbs.set(at, image));
    return () => {
      maker = null;
      video.removeAttribute('src');
      video.load(); // lets the browser drop the file
    };
  });
  const thumbEvery = $derived(thumbStep((viewWidth * zoom) / (to - from)));
  const thumbList = $derived(
    preview ? thumbTimes(Math.max(from, shown[0]), Math.min(to, shown[1]), thumbEvery) : [],
  );
  $effect(() => {
    const times = thumbList;
    void preview;
    untrack(() => maker?.want(times));
  });
  /** Puts a grabbed frame into its place on the track. */
  const showThumb = (image: HTMLCanvasElement) => (el: HTMLElement) => {
    image.className = 'h-full w-full object-cover';
    el.replaceChildren(image);
  };

  /** Chat activity as bars, one per second, scaled to the busiest second. */
  const chatPath = $derived.by(() => {
    if (!chat) return '';
    const top = Math.max(0, ...chat.counts);
    if (!top) return '';
    return chat.counts
      .map((n, i) =>
        n ? `M${chat.from + i} 1h1V${(1 - (0.15 + (0.85 * n) / top)).toFixed(3)}h-1z` : '',
      )
      .join('');
  });

  const seek = (s: number) => (playhead = Math.min(Math.max(from, s), to));

  /**
   * The editor's timeline keys (#303), called by the panel for keys pressed anywhere in the
   * editor outside a field. Returns whether the key was one of them.
   */
  export function key(e: KeyboardEvent): boolean {
    const mod = e.ctrlKey || e.metaKey;
    if (mod || e.altKey) {
      if (!(mod && !e.altKey && e.key.toLowerCase() === 'b')) return false;
      splitHere();
      return true;
    }
    const step = e.shiftKey ? 1 : FRAME;
    const edges = [...new Set(segs.flat())].sort((a, b) => a - b);
    switch (e.key) {
      case 'ArrowLeft':
        seek(playhead - step);
        break;
      case 'ArrowRight':
        seek(playhead + step);
        break;
      case ',':
        seek(playhead - FRAME);
        break;
      case '.':
        seek(playhead + FRAME);
        break;
      case 'ArrowUp':
        seek(edges.filter((s) => s < playhead - 1e-6).at(-1) ?? playhead);
        break;
      case 'ArrowDown':
        seek(edges.find((s) => s > playhead + 1e-6) ?? playhead);
        break;
      case 'Home':
        seek(start);
        break;
      case 'End':
        seek(end);
        break;
      case 'i':
      case 'I':
        apply(setIn(model, playhead, from));
        break;
      case 'o':
      case 'O':
        apply(setOut(model, playhead, to));
        break;
      case 's':
      case 'S':
        splitHere();
        break;
      case 'Delete':
      case 'Backspace':
        if (!selected.length) return false;
        deleteSelected();
        break;
      default:
        return false;
    }
    return true;
  }

  function move(e: PointerEvent) {
    if (drag) moveEdge(drag.i, drag.side, at(e.clientX), e.altKey);
    else if (scrubbing) playhead = at(e.clientX);
  }

  function up() {
    drag = null;
    scrubbing = false;
  }

  /** Label, range and value of an edge: the outer ones are the clip's start and end. */
  function edge(i: number, side: 0 | 1) {
    const [a, b] = segs[i] ?? [0, 0];
    const outer = (side === 0 && i === 0) || (side === 1 && i === segs.length - 1);
    const label = outer
      ? t(side === 0 ? 'clips.trim.start' : 'clips.trim.end')
      : t(side === 0 ? 'clips.segment.start' : 'clips.segment.end', { n: i + 1 });
    return side === 0
      ? { label, outer, value: a, min: segs[i - 1]?.[1] ?? from, max: b - MIN_SEGMENT }
      : { label, outer, value: b, min: a + MIN_SEGMENT, max: segs[i + 1]?.[0] ?? to };
  }
</script>

<div class="flex flex-col gap-1">
  <div class="flex flex-wrap items-center gap-2 text-xs">
    <button type="button" class="btn-secondary px-2" onclick={splitHere}>
      {t('clips.segment.split')}
    </button>
    <button
      type="button"
      class="btn-secondary px-2"
      disabled={!selected.length}
      onclick={deleteSelected}
    >
      {t('clips.segment.delete')}
    </button>
    {#if pauses.length}
      <button type="button" class="btn-secondary px-2" onclick={() => decide(true)}>
        {t(picked.length ? 'clips.pauses.cut_one' : 'clips.pauses.cut_all', { s: askedLength })}
      </button>
      <button type="button" class="btn-secondary px-2" onclick={() => decide(false)}>
        {t(picked.length ? 'clips.pauses.keep_one' : 'clips.pauses.keep_all')}
      </button>
    {/if}
    <button type="button" class="btn-secondary ml-auto px-2" onclick={fitClip}>
      {t('clips.timeline.fit')}
    </button>
    <label class="text-fg-muted flex items-center gap-2">
      {t('clips.timeline.zoom')}
      <input
        type="range"
        min="1"
        max={zoomMax}
        step="any"
        class="w-24"
        value={zoom}
        oninput={(e) => setZoom(Number(e.currentTarget.value))}
      />
    </label>
  </div>
  <div class="border-line bg-surface-2 flex overflow-hidden rounded border text-xs">
    <div class="border-line text-fg-muted flex w-24 shrink-0 flex-col border-r" aria-hidden="true">
      <div class="border-line h-6 border-b"></div>
      <div class="border-line flex h-10 items-center border-b px-2">
        V1 · {t('clips.timeline.video')}
      </div>
      <div class="border-line flex h-6 items-center border-b px-2">
        T2 · {t('clips.timeline.hook')}
      </div>
      <div class="border-line flex h-6 items-center border-b px-2">
        T1 · {t('clips.timeline.text')}
      </div>
      <div class="border-line flex h-6 items-center border-b px-2">
        A1 · {t('clips.timeline.audio')}
      </div>
      <div class="flex h-4 items-center px-2 text-[10px]">{t('clips.timeline.chat')}</div>
    </div>
    <div
      bind:this={scroller}
      class="min-w-0 flex-1 overflow-x-auto"
      onscroll={() => (scrollLeft = scroller?.scrollLeft ?? 0)}
      {@attach wheel}
    >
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
              {tickLabel(s, tick)}
            </span>
          {/each}
        </div>
        <div
          bind:this={strip}
          class="border-line bg-surface relative h-10 touch-none border-b select-none"
          onpointerdown={scrub}
          onpointermove={move}
          onpointerup={up}
          onpointercancel={up}
          role="presentation"
        >
          {#each thumbList as at (at)}
            {const image = $derived(thumbs.get(at))}
            {#if image}
              <div
                class="pointer-events-none absolute inset-y-0 overflow-hidden opacity-40"
                style:left="{pct(at)}%"
                style:width="{pct(at + thumbEvery) - pct(at)}%"
                {@attach showThumb(image)}
              ></div>
            {/if}
          {/each}
          <!-- Where the clip was before the change. -->
          <div
            class="border-fg-muted/40 absolute inset-y-2 rounded border border-dashed"
            style:left="{pct(original.start)}%"
            style:width="{pct(original.end) - pct(original.start)}%"
          ></div>
          {#each removed as [a, b], i (i)}
            <div
              class="bg-canvas/70 border-danger absolute inset-y-1 border-y-2 border-dashed"
              style:left="{pct(Math.max(a, start))}%"
              style:width="{pct(Math.min(b, end)) - pct(Math.max(a, start))}%"
              style:background-image={HATCH}
              data-cut={i}
            ></div>
          {/each}
          {#each segs as [a, b], i (i)}
            {const on = $derived(selected.includes(i))}
            {const layout = $derived(segLooks[i]?.layout)}
            <button
              type="button"
              aria-pressed={on}
              aria-label={t('clips.segment.label', {
                n: i + 1,
                from: formatTime(a),
                to: formatTime(b),
              }) + (layout ? `, ${t(`clips.layout.${layout}`)}` : '')}
              class="absolute inset-y-1 rounded border-2 outline-offset-2 {invalid
                ? 'bg-danger/40'
                : 'bg-accent/40'} {on ? 'border-fg' : 'border-transparent'}"
              style:left="{pct(a)}%"
              style:width="{pct(b) - pct(a)}%"
              onpointerdown={(e) => e.stopPropagation()}
              onclick={(e) => select(i, e.shiftKey)}
            >
              <!-- The layout band (#309) -->
              {#if layout}
                <span
                  class="bg-canvas/80 text-fg absolute inset-x-0 bottom-0 truncate px-1 text-left text-[9px] leading-3"
                >
                  {t(`clips.layout.${layout}`)}
                </span>
              {/if}
            </button>
            {#each [0, 1] as const as side (side)}
              {const h = $derived(edge(i, side))}
              <div
                role="slider"
                tabindex="0"
                data-edge={h.outer ? (side === 0 ? 'start' : 'end') : undefined}
                aria-label={h.label}
                aria-valuemin={h.min}
                aria-valuemax={h.max}
                aria-valuenow={h.value}
                aria-valuetext={formatTime(h.value)}
                class="absolute inset-y-0 -translate-x-1/2 cursor-ew-resize rounded outline-offset-2 {h.outer
                  ? 'w-3'
                  : 'w-1.5'} {invalid ? 'bg-danger' : 'bg-accent'} {drag?.i === i &&
                drag.side === side
                  ? 'ring-fg ring-2'
                  : ''}"
                style:left="{pct(h.value)}%"
                onpointerdown={(e) => downOnEdge(i, side, e)}
                onkeydown={(e) => keyOnEdge(i, side, e)}
              ></div>
            {/each}
          {/each}
          <!-- Pauses the core cuts out by itself (#315): on top of the segment they are in. -->
          {#each pauses as [a, b] (a)}
            <button
              type="button"
              aria-pressed={pause === a}
              aria-label={t('clips.pauses.label', { from: formatTime(a), to: formatTime(b) })}
              {@attach tooltip(t('clips.pauses.hint'))}
              class="border-warning absolute inset-y-2 border-2 border-dotted outline-offset-2 {pause ===
              a
                ? 'bg-warning/60'
                : 'bg-warning/25'}"
              style:left="{pct(a)}%"
              style:width="{pct(b) - pct(a)}%"
              onpointerdown={(e) => e.stopPropagation()}
              onclick={() => (pause = pause === a ? null : a)}
            ></button>
          {/each}
        </div>
        <HookTrack
          text={hook}
          times={hookTimes}
          {kept}
          targets={[playhead, ...segs.flat(), ...marks]}
          {tolerance}
          {pct}
          {at}
          ontimes={onhook}
        />
        <SubtitleTrack
          {chunks}
          clip={{ start, end }}
          {playhead}
          targets={[playhead, ...segs.flat()]}
          {tolerance}
          pxPerSecond={(viewWidth * zoom) / (to - from)}
          {pct}
          {at}
          {inView}
          {onwords}
          {onopen}
        />
        <AudioTrack
          {from}
          {to}
          {shown}
          {start}
          {end}
          {kept}
          words={chunks.flat()}
          {wave}
          {music}
          {musicOffset}
          {ducking}
          {effects}
          targets={[playhead, ...segs.flat(), ...marks]}
          {tolerance}
          {pct}
          {at}
          {onoffset}
          {oneffects}
        />
        <div class="border-line relative h-4 border-t">
          {#if chatPath}
            <svg
              class="text-accent/60 pointer-events-none absolute inset-0 h-full w-full"
              viewBox="{from} 0 {to - from} 1"
              preserveAspectRatio="none"
              aria-hidden="true"
            >
              <path d={chatPath} fill="currentColor" />
            </svg>
          {/if}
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
        ></div>
      </div>
    </div>
  </div>
</div>
