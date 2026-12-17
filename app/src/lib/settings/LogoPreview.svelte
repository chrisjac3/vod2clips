<script lang="ts">
  // The logo on a 9:16 frame (#221), placed as the core does (`logo.ts`). Drag it to move it,
  // drag the corner to resize it; arrow keys move it, + and − resize it. It snaps to the middle,
  // the seam and a margin from the edges.
  import { capturePointer } from '../pointer';
  import {
    clampCentre,
    clampWidth,
    FRAME,
    place,
    snap,
    type Guides,
    type LogoInfo,
    type LogoSettings,
  } from './logo';

  let {
    src,
    info,
    settings,
    splitHeight,
    background = null,
    label,
    moveLabel,
    sizeLabel,
    onchange,
  }: {
    /** URL of the logo image; null when there is none. */
    src: string | null;
    info: LogoInfo | null;
    settings: LogoSettings;
    /** The seam between camera and game in the split layout. */
    splitHeight: number;
    /** A frame of a clip (`data:` URL) to draw on instead of the plain background (#165). */
    background?: string | null;
    label: string;
    /** Names of the logo (moved with the arrow keys) and of the corner (its width). */
    moveLabel: string;
    sizeLabel: string;
    /** The new centre and width; the logo then stays at that place in every layout. */
    onchange: (next: { x: number; y: number; width: number }) => void;
  } = $props();

  const WIDTH = 270; // preview width in px
  const scale = WIDTH / FRAME.w;

  const at = $derived(info ? place(info, settings, splitHeight) : null);
  let guides = $state<Guides>({ x: null, y: null });
  let frame = $state<HTMLElement>();
  let grab: { mode: 'move' | 'size'; dx: number; dy: number; startX: number; w: number } | null =
    null;

  function point(e: PointerEvent) {
    const r = frame?.getBoundingClientRect();
    return { x: (e.clientX - (r?.left ?? 0)) / scale, y: (e.clientY - (r?.top ?? 0)) / scale };
  }

  function centre() {
    return at ? { cx: at.left + at.w / 2, cy: at.top + at.h / 2 } : { cx: 0, cy: 0 };
  }

  function emit(cx: number, cy: number, width: number) {
    const w = clampWidth(width);
    const h = info ? (w * info.h) / info.w : 0;
    const c = clampCentre(cx, cy, w, h);
    onchange({ x: c.x, y: c.y, width: w });
  }

  function down(e: PointerEvent, mode: 'move' | 'size') {
    if (!at) return;
    e.preventDefault();
    e.stopPropagation();
    const p = point(e);
    const { cx, cy } = centre();
    grab = { mode, dx: p.x - cx, dy: p.y - cy, startX: p.x, w: at.w };
    capturePointer(e.currentTarget as HTMLElement, e.pointerId);
    (e.currentTarget as HTMLElement).focus();
  }

  function move(e: PointerEvent) {
    if (!grab || !at) return;
    const p = point(e);
    if (grab.mode === 'size') {
      const { cx, cy } = centre();
      // The centre stays put: the corner moves half the change in width
      emit(cx, cy, grab.w + 2 * (p.x - grab.startX));
      return;
    }
    const s = snap(p.x - grab.dx, p.y - grab.dy, at.w, at.h, splitHeight);
    guides = s.guides;
    emit(s.cx, s.cy, at.w);
  }

  function up() {
    grab = null;
    guides = { x: null, y: null };
  }

  function key(e: KeyboardEvent) {
    if (!at) return;
    const step = e.shiftKey ? 50 : 10;
    const { cx, cy } = centre();
    const by: Record<string, [number, number]> = {
      ArrowLeft: [-step, 0],
      ArrowRight: [step, 0],
      ArrowUp: [0, -step],
      ArrowDown: [0, step],
    };
    const d = by[e.key];
    if (d) {
      e.preventDefault();
      emit(cx + d[0], cy + d[1], at.w);
    } else if (e.key === '+' || e.key === '=' || e.key === '-') {
      e.preventDefault();
      emit(cx, cy, at.w * (e.key === '-' ? 0.9 : 1.1));
    }
  }
</script>

<figure class="flex flex-col items-center gap-2">
  <div
    bind:this={frame}
    role="group"
    aria-label={label}
    class="relative overflow-hidden rounded-lg select-none"
    style="width: {WIDTH}px; height: {WIDTH * (FRAME.h / FRAME.w)}px; background: {background
      ? `center / cover no-repeat url('${background}')`
      : `linear-gradient(#2a2f3a 0 ${splitHeight * scale}px, #1b4b3a ${splitHeight * scale}px 100%)`};"
  >
    <span
      aria-hidden="true"
      class="pointer-events-none absolute inset-x-0 border-t border-dashed border-white/40"
      style="top: {splitHeight * scale}px"
    ></span>
    {#if guides.x !== null}
      <span
        data-testid="guide-x"
        aria-hidden="true"
        class="bg-accent pointer-events-none absolute inset-y-0 w-px"
        style="left: {guides.x * scale}px"
      ></span>
    {/if}
    {#if guides.y !== null}
      <span
        data-testid="guide-y"
        aria-hidden="true"
        class="bg-accent pointer-events-none absolute inset-x-0 h-px"
        style="top: {guides.y * scale}px"
      ></span>
    {/if}
    {#if src && at}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (moved with the mouse and the arrow keys) -->
      <div
        role="application"
        tabindex="0"
        aria-label={moveLabel}
        aria-roledescription="logo"
        class="absolute cursor-move touch-none outline-offset-2"
        style="left: {at.left * scale}px; top: {at.top * scale}px; width: {at.w *
          scale}px; height: {at.h * scale}px"
        onpointerdown={(e) => down(e, 'move')}
        onpointermove={move}
        onpointerup={up}
        onkeydown={key}
      >
        <img {src} alt="" draggable="false" class="pointer-events-none h-full w-full" />
        <span
          role="slider"
          tabindex="-1"
          aria-label={sizeLabel}
          aria-valuemin={16}
          aria-valuemax={2160}
          aria-valuenow={at.w}
          class="bg-accent absolute right-0 bottom-0 h-3 w-3 cursor-nwse-resize rounded-sm border border-white"
          onpointerdown={(e) => down(e, 'size')}
          onpointermove={move}
          onpointerup={up}
        ></span>
      </div>
    {/if}
  </div>
</figure>
