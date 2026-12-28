<script lang="ts">
  // Which parts of the picture a layout shows (#310): rectangles on the source frame, dragged to
  // move them, by the corner to resize them, or with the arrow keys.
  import { t } from '../i18n/index.svelte';
  import { capturePointer } from '../pointer';
  import { areas, moveRect, resizeRect, withArea, type Area, type Part } from './edit/crop';
  import type { Look } from './edit/segments';

  let {
    look,
    pipeline,
    preview,
    playhead,
    onchange,
    ondrag,
  }: {
    look: Look;
    pipeline: Record<string, unknown>;
    /** The loaded preview, shown behind the rectangles. */
    preview: { src: string; offset: number } | null;
    playhead: number;
    onchange: (look: Look) => void;
    /** A drag starts or ends. */
    ondrag: (active: boolean) => void;
  } = $props();

  let frame: HTMLDivElement | undefined = $state();
  let video: HTMLVideoElement | undefined = $state();
  /** The source's height at a width of 1920, as the monitor counts. */
  let height = $state(1080);
  const list = $derived(areas(look, pipeline, 1920, height));

  /** Shows the frame at the playhead. While playing, one seek has to end before the next. */
  function follow() {
    if (!video || !preview || video.seeking) return;
    const at = Math.min(Math.max(0, playhead - preview.offset), video.duration || Infinity);
    if (Math.abs(video.currentTime - at) > 0.02) video.currentTime = at;
  }
  $effect(follow);

  /** A drag: the rectangle and the pointer where it began. */
  let drag: { area: Area; resize: boolean; x: number; y: number } | null = null;

  function down(area: Area, resize: boolean, e: PointerEvent) {
    e.preventDefault();
    e.stopPropagation();
    drag = { area, resize, x: e.clientX, y: e.clientY };
    ondrag(true);
    capturePointer(frame, e.pointerId);
    (e.currentTarget as HTMLElement).closest('button')?.focus();
  }

  function up() {
    drag = null;
    ondrag(false);
  }

  function move(e: PointerEvent) {
    const size = frame?.getBoundingClientRect();
    if (!drag || !size?.width || !size.height) return;
    const { part, rect } = drag.area;
    const dx = (e.clientX - drag.x) / size.width;
    const dy = (e.clientY - drag.y) / size.height;
    set(part, drag.resize ? resizeRect(rect, rect.w + dx) : moveRect(rect, dx, dy));
  }

  const set = (part: Part, rect: Area['rect']) => onchange(withArea(look, part, rect));

  function key({ part, rect }: Area, e: KeyboardEvent) {
    const step = 0.01;
    const by = {
      ArrowLeft: [-step, 0],
      ArrowRight: [step, 0],
      ArrowUp: [0, -step],
      ArrowDown: [0, step],
    }[e.key];
    if (!by) return;
    e.preventDefault(); // not the timeline's arrow keys
    const [dx = 0, dy = 0] = by;
    // Resizing: right and down make it larger
    set(part, e.shiftKey ? resizeRect(rect, rect.w + dx + dy) : moveRect(rect, dx, dy));
  }
</script>

<div
  bind:this={frame}
  role="group"
  aria-label={t('clips.crop.label')}
  class="border-line bg-surface-2 relative w-full max-w-xl touch-none overflow-hidden rounded border select-none"
  style:aspect-ratio="1920 / {height}"
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
>
  {#if preview}
    <video
      bind:this={video}
      src={preview.src}
      muted
      playsinline
      preload="auto"
      class="pointer-events-none absolute inset-0 h-full w-full"
      onseeked={follow}
      onloadedmetadata={(e) => {
        const v = e.currentTarget;
        if (v.videoWidth) height = (v.videoHeight / v.videoWidth) * 1920;
      }}
    ></video>
  {/if}
  {#each list as area (area.part)}
    {const r = $derived(area.rect)}
    <button
      type="button"
      aria-label={t(`clips.crop.${area.part}`)}
      class="absolute cursor-move border-2 text-left {area.part === 'facecam'
        ? 'border-warning bg-warning/15'
        : 'border-success bg-success/15'}"
      style:left="{r.x * 100}%"
      style:top="{r.y * 100}%"
      style:width="{r.w * 100}%"
      style:height="{r.h * 100}%"
      onpointerdown={(e) => down(area, false, e)}
      onkeydown={(e) => key(area, e)}
    >
      <span class="bg-canvas/80 text-fg absolute top-0 left-0 px-1 text-[10px]">
        {t(`clips.crop.${area.part}_short`)}
      </span>
      <span
        role="presentation"
        class="bg-fg absolute right-0 bottom-0 h-3 w-3 cursor-nwse-resize"
        onpointerdown={(e) => down(area, true, e)}
      ></span>
    </button>
  {/each}
</div>
