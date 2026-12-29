<script lang="ts">
  // The edited clip played live, without rendering (#292): the source section drawn in the
  // vertical layout from the settings, skipping the ranges cut out, with the chosen music and
  // the hook and subtitles laid over it, gapless over the cuts (#300). Approximate on purpose:
  // the ducking follows the words, not the sound (#314), and the camera is only as the last render
  // found it (#308). It fills the height it is given (#297); the canvas follows the screen's pixel ratio, at most the
  // 1080×1920 frame.
  import { convertFileSrc } from '@tauri-apps/api/core';
  import { Pause, Play, SkipBack } from '@lucide/svelte';
  import { tick as settled, untrack, type Snippet } from 'svelte';

  import { errorText, reviewApi, type PlanSegment, type StillRequest } from '../api';
  import { t } from '../i18n/index.svelte';
  import { layoutDraws, W } from './edit/layout';
  import { layoutAt, lookPixels, planPixels, planShares } from './edit/plan';
  import { lookAt, type LookStep } from './edit/segments';
  import { PiecePlayer } from './edit/playback';
  import { musicAt, startsIn } from './edit/mix';
  import { pieces, toOutput } from './edit/time';
  import { tooltip } from '../components/tooltip';

  let {
    vodId,
    index,
    start,
    end,
    cuts,
    range,
    pipeline,
    plan = [],
    looks = [],
    music = null,
    volume = 1,
    musicOffset = 0,
    duck = () => 1,
    effects = [],
    effectVolume = 1,
    playhead = $bindable(),
    playing = $bindable(false),
    onsource,
    onstill,
    children,
  }: {
    vodId: string;
    /** 1-based clip number in the VOD's selection. */
    index: number;
    start: number;
    end: number;
    /** Ranges cut out inside the clip, sorted; playback jumps over them. */
    cuts: [number, number][];
    /** The part of the VOD the timeline shows; loaded as one section. */
    range: { from: number; to: number };
    pipeline: Record<string, unknown>;
    /** The layouts of the last render, used where the settings say automatic. */
    plan?: PlanSegment[];
    /** The layouts chosen in the editor (#309); they win over the rest. */
    looks?: LookStep[];
    /** The music file to play along, or null. */
    music?: string | null;
    /** Music volume, 0–1. */
    volume?: number;
    /** Second of the track the music starts at (#314). */
    musicOffset?: number;
    /** The music's gain under speech, by seconds of the output. */
    duck?: (out: number) => number;
    /** Sound effects: seconds of the output and their files. */
    effects?: { at: number; file: string }[];
    /** Their volume, 0–1. */
    effectVolume?: number;
    /** VOD seconds. */
    playhead: number;
    playing?: boolean;
    /** The loaded preview: its URL and the VOD second at its time 0 (#304). */
    onsource?: (src: string, offset: number) => void;
    /** The frame at the playhead as the render makes it (#316), as an image URL. */
    onstill?: ((shown: Pick<StillRequest, 'layout' | 'params'>) => Promise<string>) | undefined;
    /** Hook and subtitles, drawn over the video in a frame of 216×384; they can be moved before the
     * preview is loaded too (#305). */
    children?: Snippet;
  } = $props();

  /** Height the monitor may take; 0 until measured (and in tests). */
  let room = $state(0);
  function measure(el: HTMLElement) {
    if (typeof ResizeObserver === 'undefined') return; // jsdom
    const observer = new ResizeObserver(() => (room = el.clientHeight));
    observer.observe(el);
    return () => observer.disconnect();
  }
  /** Shown size in CSS pixels: 9:16, at least 112×200 (the smallest window leaves 223); 270×480
   * before it is measured. */
  const CW = $derived(Math.round(((room > 0 ? Math.max(200, room) : 480) * 9) / 16));
  const CH = $derived(Math.round((CW * 16) / 9));
  /** Canvas pixels: the shown size times the pixel ratio, at most 1080×1920. */
  const PW = $derived(Math.min(1080, Math.round(CW * (globalThis.devicePixelRatio || 1))));
  const PH = $derived(Math.round((PW * 16) / 9));

  /** Two videos of the section take turns over the cuts; `shown` is the one drawn. */
  let videos = $state<HTMLVideoElement[]>([]);
  let shown = $state(0);
  const video = $derived(videos[shown]);
  let player: PiecePlayer<HTMLVideoElement> | null = null;
  let audio = $state<HTMLAudioElement>();
  let canvas = $state<HTMLCanvasElement>();
  /** The loaded section: its file, the VOD second at its time 0, and the VOD range it covers. */
  let source = $state<{ src: string; offset: number; from: number; to: number } | null>(null);
  let loading = $state(false);
  let error = $state('');
  let raf = 0;

  const stale = $derived(!!source && (start < source.from || end > source.to));
  const kept = $derived(pieces(start, end, cuts));
  /** Seconds into the rendered clip for a VOD second. */
  const outTime = (s: number) => toOutput(kept, s);
  const clock = (s: number) => `${Math.floor(s / 60)}:${(s % 60).toFixed(1).padStart(4, '0')}`;

  const layout = $derived.by(() => {
    const l = String(pipeline['layout'] ?? 'auto');
    if (l === 'split' || l === 'crop' || l === 'blur') return l;
    const camera = (pipeline['camera'] ?? {}) as Record<string, unknown>;
    return camera['source'] === 'none' ? 'blur' : 'auto';
  });

  /** Camera and game area until the preview is loaded, for orientation. */
  const seam = $derived.by(() => {
    const y = (Number(pipeline['split_cam_height'] ?? 620) / 1920) * 100;
    return `linear-gradient(#2a2f3a 0 ${y}%, #1b4b3a ${y}% 100%)`;
  });

  async function load() {
    loading = true;
    error = '';
    const from = Math.max(0, Math.min(range.from, start));
    const to = Math.max(range.to, end);
    try {
      const p = await reviewApi.proxy(vodId, index, from, to);
      source = { src: convertFileSrc(p.file), offset: from - p.start, from, to };
      onsource?.(source.src, source.offset);
    } catch (e) {
      error = errorText(e);
    } finally {
      loading = false;
    }
  }

  /** The layout at the playhead and its parameters in pixels of a 1920 px wide source. */
  function shapeNow(height: number) {
    const chosen = lookAt(looks, playhead);
    if (chosen.layout) return { shape: chosen.layout, params: lookPixels(chosen, 1920, height) };
    const found = layout === 'auto' ? layoutAt(plan, playhead) : undefined;
    return {
      shape: found?.layout ?? (layout === 'auto' ? 'split' : layout),
      params: found ? planPixels(found.params, 1920, height) : {},
    };
  }

  /** The render's frame laid over the picture (#316); any move or edit takes it away. */
  let still = $state('');
  let comparing = $state(false);
  let asked = 0;
  async function compare() {
    if (still) return void (still = '');
    const v = video;
    if (!onstill || !v?.videoWidth) return;
    pause();
    comparing = true;
    error = '';
    await settled(); // the pause itself must not count as a change
    const mine = ++asked;
    try {
      const height = (v.videoHeight * 1920) / v.videoWidth;
      const { shape, params } = shapeNow(height);
      const url = await onstill({ layout: shape, params: planShares(params, 1920, height) });
      if (mine === asked) still = url; // else the picture has changed since
    } catch (e) {
      if (mine === asked) error = errorText(e);
    } finally {
      comparing = false;
    }
  }
  $effect(() => {
    void [playhead, playing, kept, looks, onstill];
    asked += 1;
    still = '';
  });

  /** The current frame in the layout, in the steps the render takes (#307). */
  function draw() {
    const v = video;
    const ctx = canvas?.getContext('2d');
    if (!v || !ctx || v.readyState < 2 || !v.videoWidth) return;
    ctx.filter = 'none';
    ctx.fillStyle = '#000';
    ctx.fillRect(0, 0, PW, PH);
    // The preview is smaller than the VOD: the facecam is in pixels of the 1920 px wide VOD.
    const k = v.videoWidth / 1920;
    const S = PW / W;
    const height = v.videoHeight / k;
    const { shape, params } = shapeNow(height);
    for (const d of layoutDraws(shape, params, pipeline, 1920, height)) {
      ctx.filter = d.blur ? `blur(${d.blur * S}px) brightness(${1 + d.brightness})` : 'none';
      const [sx, sy, sw, sh] = d.src;
      const [dx, dy, dw, dh] = d.dst;
      ctx.drawImage(v, sx * k, sy * k, sw * k, sh * k, dx * S, dy * S, dw * S, dh * S);
    }
    ctx.filter = 'none';
  }

  /** The music at its place for `out` seconds of the output. */
  function seekMusic(out: number) {
    if (audio) audio.currentTime = musicAt(musicOffset, out, audio.duration);
  }

  /** The effects sounding now, and how far into the output they were started. */
  let sounding: HTMLAudioElement[] = [];
  let heardTo = 0;
  function playEffects(out: number) {
    for (const fx of startsIn(effects, heardTo, out)) {
      const el = new Audio(convertFileSrc(fx.file));
      el.volume = Math.min(1, Math.max(0, effectVolume));
      el.playbackRate = rate;
      sounding.push(el);
      void el.play().catch(() => {}); // the clip still plays without it
    }
    heardTo = out;
  }
  function stopEffects() {
    for (const el of sounding) el.pause();
    sounding = [];
  }

  function tick() {
    if (!player || !playing) return;
    const at = player.step();
    shown = videos.indexOf(player.video);
    if (at === null) {
      pause();
      playhead = end;
    } else {
      playhead = at;
      const out = outTime(at);
      if (audio) audio.volume = volume * duck(out);
      playEffects(out);
    }
    draw();
    if (playing) raf = requestAnimationFrame(tick);
  }

  /** Plays from VOD second `at` on (inside a cut: from the next piece). */
  async function playFrom(at: number) {
    const [a, b] = videos;
    if (!a || !b || !source) return;
    player?.pause();
    player = new PiecePlayer([a, b], source.offset, kept);
    try {
      const from = (await player.start(at)) ?? (await player.start(start));
      if (from === null) return;
      shown = videos.indexOf(player.video);
      playhead = from;
      stopEffects();
      heardTo = outTime(from) - 0.001;
      if (audio) {
        seekMusic(outTime(from));
        audio.volume = volume * duck(outTime(from));
        void audio.play().catch(() => {}); // the clip still plays without its music
      }
      playing = true;
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(tick);
    } catch (e) {
      error = errorText(e);
    }
  }

  function play() {
    void playFrom(playhead < start || playhead >= end - 0.05 ? start : playhead);
  }

  function pause() {
    cancelAnimationFrame(raf);
    player?.pause();
    for (const v of videos) v?.pause();
    audio?.pause();
    stopEffects();
    playing = false;
  }

  // Keys from the editor (#303): Space, K and L.
  /** Playback speed: L while playing doubles it, up to 4×. */
  let rate = $state(1);
  $effect(() => {
    for (const v of videos) if (v) v.playbackRate = rate;
    if (audio) audio.playbackRate = rate;
  });
  export function toggle() {
    if (playing) return pause();
    rate = 1;
    play();
  }
  export function forward() {
    if (playing) rate = Math.min(rate * 2, 4);
    else toggle();
  }
  export function stop() {
    pause();
    rate = 1;
  }

  // A move of the playhead by hand shows that frame, and while playing goes on from there; the
  // playback's own small steps are not moves.
  $effect(() => {
    const v = video;
    const at = playhead;
    if (!v || !source) return;
    const time = at - source.offset;
    if (Math.abs(v.currentTime - time) <= (playing ? 0.3 : 0.04)) {
      if (!playing) draw();
    } else if (playing) {
      void playFrom(at);
    } else {
      v.currentTime = time;
      seekMusic(outTime(at));
    }
  });
  $effect(() => {
    if (audio)
      audio.volume = volume * (untrack(() => playing) ? duck(outTime(untrack(() => playhead))) : 1);
  });
  // An edit while playing (a new cut, a trim) goes on with the new pieces.
  $effect(() => {
    void kept;
    if (untrack(() => playing)) void playFrom(untrack(() => playhead));
  });
  // A new start of the music is heard at once.
  $effect(() => {
    void musicOffset;
    untrack(() => seekMusic(outTime(playhead)));
  });
  // A new size clears the canvas: draw the frame again.
  $effect(() => {
    void [PW, PH];
    draw();
  });
  // Closing the editor stops playback.
  $effect(() => () => pause());
</script>

<div class="flex h-full min-h-0 flex-col items-center gap-2">
  <div class="flex min-h-0 w-full flex-1 justify-center overflow-hidden" {@attach measure}>
    <div
      role="group"
      aria-label={t('clips.monitor.label')}
      class="relative overflow-hidden rounded-lg bg-black"
      style:background={source ? undefined : seam}
      style:width="{CW}px"
      style:height="{CH}px"
    >
      <canvas bind:this={canvas} width={PW} height={PH} class="absolute inset-0 h-full w-full"
      ></canvas>
      <!-- Under hook and subtitles, which can be dragged over it; only its button is on top. Kept
        short, so that it ends below the subtitles' usual place. -->
      {#if !source || stale}
        <div
          class="absolute inset-x-0 bottom-0 flex flex-col items-center gap-2 bg-black/70 p-3 text-center text-xs text-white"
        >
          <!-- No room for the hint in a low window; the button's tooltip has it too -->
          {#if stale || CW >= 180}
            <p>{t(stale ? 'clips.monitor.stale' : 'clips.monitor.hint')}</p>
          {/if}
          <button
            type="button"
            class="btn-primary relative z-10 {CW < 180 ? 'px-2 text-xs' : ''}"
            {@attach tooltip(t('clips.monitor.hint_more'))}
            disabled={loading}
            onclick={load}
          >
            {t(loading ? 'clips.monitor.loading' : 'clips.monitor.load')}
          </button>
          {#if error}
            <p role="alert" class="text-danger break-words">{error}</p>
          {/if}
        </div>
      {/if}
      <!-- Scaled with a transform, so that pointer positions are the same in every webview -->
      <div
        class="pointer-events-none absolute top-0 left-0 origin-top-left"
        style:transform="scale({CW / 216})"
      >
        {@render children?.()}
      </div>
      {#if still}
        <img src={still} alt={t('clips.monitor.still')} class="absolute inset-0 h-full w-full" />
      {/if}
      {#if source}
        {#each [0, 1] as n (n)}
          <video
            bind:this={videos[n]}
            src={source.src}
            preload="auto"
            playsinline
            muted={n !== shown}
            class="pointer-events-none absolute h-px w-px opacity-0"
            onloadedmetadata={() => {
              const v = videos[n];
              if (v && source && n === shown) v.currentTime = playhead - source.offset;
            }}
            onseeked={() => {
              if (n === shown) draw();
            }}
          ></video>
        {/each}
        {#if music}
          <audio bind:this={audio} src={convertFileSrc(music)} preload="auto" loop></audio>
        {/if}
      {/if}
    </div>
  </div>
  <div class="flex items-center gap-2 text-xs">
    <button
      type="button"
      class="btn-secondary px-2"
      aria-label={t('clips.monitor.to_start')}
      disabled={!source}
      onclick={() => {
        pause();
        playhead = start;
      }}
    >
      <SkipBack size={14} aria-hidden="true" />
    </button>
    <button
      type="button"
      class="btn-primary px-3"
      aria-label={t(playing ? 'clips.monitor.pause' : 'clips.monitor.play')}
      disabled={!source || stale}
      onclick={toggle}
    >
      {#if playing}<Pause size={14} aria-hidden="true" />{:else}<Play
          size={14}
          aria-hidden="true"
        />{/if}
    </button>
    <span class="text-fg-muted font-mono tabular-nums">
      {clock(outTime(Math.min(Math.max(playhead, start), end)))} / {clock(outTime(end))}
    </span>
  </div>
  {#if source && !stale && onstill}
    <button
      type="button"
      class="btn-secondary px-2 text-xs"
      aria-pressed={!!still}
      disabled={comparing}
      onclick={compare}
    >
      {t(comparing ? 'clips.monitor.comparing' : 'clips.monitor.compare')}
    </button>
    {#if error}
      <p role="alert" class="text-danger text-xs break-words">{error}</p>
    {/if}
  {/if}
</div>
