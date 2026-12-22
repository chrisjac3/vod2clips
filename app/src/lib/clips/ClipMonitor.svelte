<script lang="ts">
  // The edited clip played live, without rendering (#292): the source section drawn in the
  // vertical layout from the settings, skipping the ranges cut out, with the chosen music and
  // the hook and subtitles laid over it, gapless over the cuts (#300). Approximate on purpose:
  // no per-VOD facecam detection, no ducking, no sound effects. It fills the height it is given
  // (#297); the canvas follows the screen's pixel ratio, at most the 1080×1920 frame.
  import { convertFileSrc } from '@tauri-apps/api/core';
  import { Pause, Play, SkipBack } from '@lucide/svelte';
  import { untrack, type Snippet } from 'svelte';

  import { errorText, reviewApi } from '../api';
  import { t } from '../i18n/index.svelte';
  import { PiecePlayer } from './edit/playback';
  import { pieces, toOutput } from './edit/time';

  let {
    vodId,
    index,
    start,
    end,
    cuts,
    range,
    pipeline,
    music = null,
    volume = 1,
    playhead = $bindable(),
    playing = $bindable(false),
    onsource,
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
    /** The music file to play along, or null. */
    music?: string | null;
    /** Music volume, 0–1. */
    volume?: number;
    /** VOD seconds. */
    playhead: number;
    playing?: boolean;
    /** The loaded preview: its URL and the VOD second at its time 0 (#304). */
    onsource?: (src: string, offset: number) => void;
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
  /** Shown size in CSS pixels: 9:16, at least 202×360; 270×480 before it is measured. */
  const CW = $derived(Math.round(((room > 0 ? Math.max(360, room) : 480) * 9) / 16));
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
    return camera['source'] === 'none' ? 'blur' : 'split';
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

  type Box = [number, number, number, number];
  /** Draws `sw`×`sh` of the video at (`sx`, `sy`) into the box, cropped to the box's shape. */
  function cover(
    ctx: CanvasRenderingContext2D,
    v: HTMLVideoElement,
    [sx, sy, sw, sh]: Box,
    [dx, dy, dw, dh]: Box,
  ) {
    const r = dw / dh;
    if (sw / sh > r) {
      sx += (sw - sh * r) / 2;
      sw = sh * r;
    } else {
      sy += (sh - sw / r) / 2;
      sh = sw / r;
    }
    ctx.drawImage(v, sx, sy, sw, sh, dx, dy, dw, dh);
  }

  /** The current frame in the layout, as `render._chain` builds it. */
  function draw() {
    const v = video;
    const ctx = canvas?.getContext('2d');
    if (!v || !ctx || v.readyState < 2 || !v.videoWidth) return;
    const [vw, vh] = [v.videoWidth, v.videoHeight];
    const [W, H] = [PW, PH];
    const S = W / 1080;
    ctx.filter = 'none';
    ctx.fillStyle = '#000';
    ctx.fillRect(0, 0, W, H);
    if (layout === 'split') {
      // The facecam rectangle is in pixels of the 1920 px wide VOD.
      const k = vw / 1920;
      const fc = (pipeline['facecam'] ?? { x: 1440, y: 0, w: 480, h: 270 }) as Record<
        string,
        number
      >;
      const camH = Number(pipeline['split_cam_height'] ?? 620) * S;
      const cam: Box = [fc['x'] ?? 0, fc['y'] ?? 0, fc['w'] ?? 0, fc['h'] ?? 0];
      cover(ctx, v, cam.map((n) => n * k) as Box, [0, 0, W, camH]);
      cover(ctx, v, [0, 0, vw, vh], [0, camH, W, H - camH]);
    } else if (layout === 'crop') {
      const sw = (vh * W) / H;
      const cx = Number(pipeline['crop_center_x'] ?? 0.5);
      ctx.drawImage(v, Math.min(Math.max(vw * cx - sw / 2, 0), vw - sw), 0, sw, vh, 0, 0, W, H);
    } else {
      ctx.filter = `blur(${Math.round(32 * S)}px) brightness(0.9)`;
      cover(ctx, v, [0, 0, vw, vh], [0, 0, W, H]);
      ctx.filter = 'none';
      const fw = W * Number(pipeline['blur_fg_zoom'] ?? 1.25);
      const sw = Math.min(vw, (vw * W) / fw);
      const [dw, dh] = [(sw * fw) / vw, (fw * vh) / vw];
      ctx.drawImage(v, (vw - sw) / 2, 0, sw, vh, (W - dw) / 2, (H - dh) / 2, dw, dh);
    }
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
      if (audio) {
        audio.currentTime = outTime(from);
        audio.volume = volume;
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
      if (audio) audio.currentTime = outTime(at);
    }
  });
  $effect(() => {
    if (audio) audio.volume = volume;
  });
  // An edit while playing (a new cut, a trim) goes on with the new pieces.
  $effect(() => {
    void kept;
    if (untrack(() => playing)) void playFrom(untrack(() => playhead));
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
      <!-- Under hook and subtitles, which can be dragged over it; only its button is on top -->
      {#if !source || stale}
        <div
          class="absolute inset-x-0 bottom-0 flex flex-col items-center gap-2 bg-black/70 p-4 text-center text-xs text-white"
        >
          <p>{t(stale ? 'clips.monitor.stale' : 'clips.monitor.hint')}</p>
          <button type="button" class="btn-primary relative z-10" disabled={loading} onclick={load}>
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
          <audio bind:this={audio} src={convertFileSrc(music)} preload="auto"></audio>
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
      onclick={() => (playing ? pause() : play())}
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
</div>
