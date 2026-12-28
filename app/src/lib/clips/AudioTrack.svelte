<script lang="ts">
  // The audio track of the timeline (#314): the source's sound, the music with its ducking, and the
  // sound effects. Dragging the music chooses where in the track it starts; effects are dragged to
  // their time, and Delete removes one.
  import type { ReviewClip, ReviewWord } from '../api';
  import { t } from '../i18n/index.svelte';
  import { capturePointer } from '../pointer';
  import { formatTime } from '../vods/review';
  import { duckGain, speech } from './edit/mix';
  import { FRAME, snap } from './edit/segments';
  import { toOutput, type Piece } from './edit/time';
  import { wavePath, type Waveform } from './edit/waveform';
  import { tooltip } from '../components/tooltip';

  let {
    from,
    to,
    shown,
    start,
    end,
    kept,
    words,
    wave,
    music,
    musicOffset,
    ducking,
    effects,
    targets,
    tolerance,
    pct,
    at,
    onoffset,
    oneffects,
  }: {
    /** VOD seconds the timeline covers, and the part of it in view. */
    from: number;
    to: number;
    shown: readonly [number, number];
    start: number;
    end: number;
    /** The parts of the VOD the output plays. */
    kept: Piece[];
    words: ReviewWord[];
    wave: Waveform | null;
    /** Name of the music; empty for none. */
    music: string;
    /** Seconds into the track where it starts; null when it cannot be chosen. */
    musicOffset: number | null;
    ducking: boolean;
    /** Their times count from `start`. */
    effects: ReviewClip['sfx'];
    /** VOD seconds the effects snap to. */
    targets: number[];
    tolerance: () => number;
    pct: (seconds: number) => number;
    at: (clientX: number) => number;
    onoffset: (offset: number) => void;
    oneffects: (effects: ReviewClip['sfx']) => void;
  } = $props();

  let track: HTMLElement | undefined = $state();
  /** The effect dragged and how far from its start it was taken, or the music with its offset and
   * the pointer's time when it began. */
  let drag = $state.raw<{ effect: number; grip: number } | { offset: number; vod: number } | null>(
    null,
  );

  const round2 = (x: number) => Math.round(x * 100) / 100;

  /** The music's gain as a line over the block, only where it is in view. */
  const duckPath = $derived.by(() => {
    if (!music || !ducking) return '';
    const [a, b] = [Math.max(start, shown[0]), Math.min(end, shown[1])];
    const spans = speech(words, kept);
    if (b <= a || !spans.length) return '';
    const step = Math.max(0.05, (b - a) / 600);
    let d = '';
    for (let s = a; s <= b; s += step) {
      const y = 1 - 0.9 * duckGain(spans, toOutput(kept, s));
      d += `${d ? 'L' : 'M'}${s.toFixed(3)} ${y.toFixed(3)}`;
    }
    return d;
  });

  const setOffset = (offset: number) => onoffset(round2(Math.min(Math.max(offset, 0), 3600)));

  function place(i: number, seconds: number) {
    const most = Math.max(0, end - start - 0.05);
    const time = round2(Math.min(Math.max(seconds, 0), most));
    oneffects(effects.map((e, k) => (k === i ? { ...e, at: time } : e)));
  }

  function down(what: NonNullable<typeof drag>, e: PointerEvent) {
    e.preventDefault();
    e.stopPropagation();
    drag = what;
    capturePointer(track, e.pointerId);
    (e.currentTarget as HTMLElement).focus();
  }

  function dragged(e: PointerEvent) {
    if (!drag) return;
    const vod = at(e.clientX);
    if ('effect' in drag) {
      const to = vod - drag.grip;
      place(drag.effect, (e.altKey ? to : snap(to, targets, tolerance())) - start);
    } else setOffset(drag.offset - (vod - drag.vod)); // to the left: a later part of the track
  }

  const arrow = (e: KeyboardEvent) =>
    e.ctrlKey || e.metaKey || e.altKey
      ? undefined
      : { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[e.key];

  function keyOnMusic(e: KeyboardEvent) {
    const by = arrow(e);
    if (!by || musicOffset === null) return;
    e.preventDefault(); // not the timeline's keys
    setOffset(musicOffset + by * (e.shiftKey ? 1 : 0.1));
  }

  function keyOnEffect(i: number, e: KeyboardEvent) {
    const by = arrow(e);
    if (by) place(i, (effects[i]?.at ?? 0) + by * (e.shiftKey ? 1 : FRAME));
    else if (e.key === 'Delete' || e.key === 'Backspace')
      oneffects(effects.filter((_, k) => k !== i));
    else return;
    e.preventDefault();
  }
</script>

<div
  bind:this={track}
  class="relative h-6 touch-none select-none"
  role="presentation"
  onpointermove={dragged}
  onpointerup={() => (drag = null)}
  onpointercancel={() => (drag = null)}
>
  {#if wave}
    <svg
      class="text-fg-muted pointer-events-none absolute inset-0 h-full w-full"
      viewBox="{from} 0 {to - from} 1"
      preserveAspectRatio="none"
      aria-hidden="true"
    >
      <path
        d={wavePath(wave, shown[0], shown[1])}
        stroke="currentColor"
        stroke-width="1"
        vector-effect="non-scaling-stroke"
      />
    </svg>
  {/if}
  {#if music}
    {#if musicOffset === null}
      <div
        class="bg-success/25 absolute inset-y-1 truncate rounded-sm px-1 text-[10px]"
        style:left="{pct(start)}%"
        style:width="{pct(end) - pct(start)}%"
      >
        ♪ {music}
      </div>
    {:else}
      <div
        role="slider"
        tabindex="0"
        aria-label={t('clips.music.offset')}
        aria-valuemin={0}
        aria-valuemax={3600}
        aria-valuenow={musicOffset}
        aria-valuetext={formatTime(musicOffset)}
        {@attach tooltip(t('clips.music.offset_drag'))}
        class="bg-success/25 absolute inset-y-1 cursor-grab truncate rounded-sm px-1 text-[10px]"
        style:left="{pct(start)}%"
        style:width="{pct(end) - pct(start)}%"
        onpointerdown={(e) => down({ offset: musicOffset, vod: at(e.clientX) }, e)}
        onkeydown={keyOnMusic}
      >
        ♪ {music}{musicOffset > 0 ? ` · ${formatTime(musicOffset)}` : ''}
      </div>
    {/if}
    {#if duckPath}
      <svg
        class="text-success pointer-events-none absolute inset-0 h-full w-full"
        viewBox="{from} 0 {to - from} 1"
        preserveAspectRatio="none"
        aria-hidden="true"
      >
        <path
          d={duckPath}
          fill="none"
          stroke="currentColor"
          stroke-width="1"
          vector-effect="non-scaling-stroke"
        />
      </svg>
    {/if}
  {/if}
  {#each effects as fx, i (i)}
    <div
      role="slider"
      tabindex="0"
      aria-label={t('clips.sfx.block', { name: fx.file })}
      aria-valuemin={0}
      aria-valuemax={end - start}
      aria-valuenow={fx.at}
      aria-valuetext={formatTime(fx.at)}
      {@attach tooltip(fx.file)}
      class="border-warning bg-warning/40 absolute inset-y-1 max-w-20 min-w-1.5 cursor-ew-resize truncate rounded-sm border-l-2 px-1 text-[10px] outline-offset-2"
      style:left="{pct(start + fx.at)}%"
      onpointerdown={(e) => down({ effect: i, grip: at(e.clientX) - start - fx.at }, e)}
      onkeydown={(e) => keyOnEffect(i, e)}
    >
      {fx.file}
    </div>
  {/each}
</div>
