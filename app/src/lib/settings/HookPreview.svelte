<script lang="ts">
  import { createDrag } from './drag.svelte';
  // The hook (title overlay) as the core draws it (`render.make_title_png`), at the preview's
  // scale (#165): box or outline, size, rounded corners, padding, above or below the seam, gap.
  type Title = {
    enabled?: boolean;
    style?: string;
    size?: number;
    radius?: number;
    pad_x?: number;
    pad_y?: number;
    position?: string;
    gap?: number;
  };

  let {
    title,
    splitHeight,
    family,
    text,
    label,
    offLabel,
    measure = canvasWidth,
    background = null,
    y = $bindable(null),
    moveLabel = '',
  }: {
    title: Title;
    /** The seam between camera and game in the split layout; the hook sits on it. */
    splitHeight: number;
    /** CSS family of the hook font (the first font file in the assets), or null for Impact. */
    family: string | null;
    /** Example hook. */
    text: string;
    label: string;
    /** Shown on the preview while the hook is off. */
    offLabel: string;
    /** Width of a line in px at a font size; null where text cannot be measured. */
    measure?: (line: string, size: number, font: string) => number | null;
    /** A frame of a clip (`data:` URL) to draw on instead of the plain background (#165); `transparent`
     * over the editor's live preview (#292). */
    background?: string | null;
    /** Centre of the hook moved by hand (#225), in px of the 1920 px frame; null follows the seam. */
    y?: number | null;
    /** Makes the hook draggable up and down (#225); the slider's name. */
    moveLabel?: string;
  } = $props();

  const W = 1080;
  const WIDTH = 216; // preview width in px; the video is 1080×1920
  const scale = WIDTH / W;
  /** Pillow's line spacing and outline width in `make_title_png`. */
  const SPACING = 8;
  const STROKE = 6;
  const EMOJI =
    /(?:(?![©®™])\p{Extended_Pictographic}|\p{Emoji_Modifier}|\p{Regional_Indicator}|\u200d|\ufe0f|\u20e3)+/gu;

  let canvas: HTMLCanvasElement | null = null;
  function canvasWidth(line: string, size: number, font: string): number | null {
    canvas ??= typeof document === 'undefined' ? null : document.createElement('canvas');
    const ctx = canvas?.getContext('2d');
    if (!ctx) return null;
    ctx.font = `${size}px ${font}`;
    return ctx.measureText(line).width;
  }

  const off = $derived(title.enabled === false);
  const boxed = $derived((title.style ?? 'box') === 'box');
  const font = $derived(`${family ? `'${family}', ` : ''}Impact, sans-serif`);
  const padX = $derived(title.pad_x ?? 30);
  const padY = $derived(title.pad_y ?? 14);
  const stroke = $derived(boxed ? 0 : STROKE);

  /** Shrink a long hook down to 62 %, else break it into two lines at 80 %, like the core. */
  const fitted = $derived.by(() => {
    // The core leaves out what the font cannot draw, such as the emojis in a Twitch clip's title
    const plain = text.replace(EMOJI, ' ');
    const upper = (plain === text ? text : plain.trim().replace(/\s+/g, ' ')).toUpperCase();
    const base = title.size ?? 80;
    const maxW = W - 80 - 2 * padX;
    let size = base;
    let width = measure(upper, size, font);
    if (width === null) return { size, lines: [upper] };
    // The core draws at double size and steps by 4 there: 2 px here.
    for (size = base; size > base * 0.62; size -= 2) {
      width = measure(upper, size, font) ?? 0;
      if (width <= maxW) return { size, lines: [upper] };
    }
    const words = upper.split(/\s+/).filter(Boolean);
    if (words.length < 2) return { size: size + 2, lines: [upper] };
    let best = 1;
    for (let i = 1; i < words.length; i++) {
      const diff = (a: number) =>
        Math.abs(words.slice(0, a).join(' ').length - words.slice(a).join(' ').length);
      if (diff(i) < diff(best)) best = i;
    }
    return {
      size: Math.trunc(base * 2 * 0.8) / 2,
      lines: [words.slice(0, best).join(' '), words.slice(best).join(' ')],
    };
  });

  const above = $derived((title.position ?? 'above') !== 'below');
  const gap = $derived(title.gap ?? 14);
  const top = $derived((above ? splitHeight - gap : splitHeight + gap) * scale);
  /** Height of the hook box in frame px, as drawn here. */
  const boxHeight = $derived(
    fitted.lines.length * fitted.size * 0.8 +
      (fitted.lines.length - 1) * SPACING +
      2 * (padY + stroke),
  );
  /** Where the hook's centre is: moved by hand, else next to the seam. */
  const centre = $derived(
    y ?? Math.round(above ? splitHeight - gap - boxHeight / 2 : splitHeight + gap + boxHeight / 2),
  );
  const drag = createDrag(
    () => centre,
    (v) => (y = v),
    () => [Math.ceil(boxHeight / 2), Math.floor(1920 - boxHeight / 2)],
    scale,
  );
</script>

<figure class="flex flex-col items-center gap-2">
  <div
    bind:this={drag.frame}
    role={moveLabel && !off ? 'group' : 'img'}
    aria-label={off ? `${label}: ${offLabel}` : label}
    class="relative overflow-hidden rounded-lg {background === 'transparent'
      ? 'pointer-events-none'
      : ''}"
    style="width: {WIDTH}px; height: {WIDTH * (16 / 9)}px; background: {background === 'transparent'
      ? 'transparent'
      : background
        ? `center / cover no-repeat url('${background}')`
        : `linear-gradient(#2a2f3a 0 ${splitHeight * scale}px, #1b4b3a ${splitHeight * scale}px 100%)`};"
  >
    {#if off}
      <span
        class="absolute inset-x-0 top-1/2 -translate-y-1/2 px-3 text-center text-xs text-white/80"
      >
        {offLabel}
      </span>
    {:else}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (a slider when moveLabel is set) -->
      <div
        data-testid="hook"
        role={moveLabel ? 'slider' : undefined}
        tabindex={moveLabel ? 0 : undefined}
        aria-label={moveLabel || undefined}
        aria-orientation={moveLabel ? 'vertical' : undefined}
        aria-valuemin={moveLabel ? 0 : undefined}
        aria-valuemax={moveLabel ? 1920 : undefined}
        aria-valuenow={moveLabel ? centre : undefined}
        onpointerdown={moveLabel ? drag.down : undefined}
        onpointermove={moveLabel ? drag.move : undefined}
        onpointerup={drag.up}
        onkeydown={moveLabel ? drag.key : undefined}
        class="absolute left-1/2 flex -translate-x-1/2 flex-col items-center text-center whitespace-nowrap {moveLabel
          ? 'pointer-events-auto cursor-ns-resize touch-none outline-offset-2'
          : 'pointer-events-none'} {y !== null
          ? '-translate-y-1/2'
          : above
            ? '-translate-y-full'
            : ''}"
        style="top: {y !== null ? y * scale : top}px; padding: {(padY + stroke) * scale}px {(padX +
          stroke) *
          scale}px; gap: {SPACING * scale}px; border-radius: {(title.radius ?? 26) *
          scale}px; background: {boxed ? '#fff' : 'transparent'}; color: {boxed
          ? '#000'
          : '#fff'}; font-family: {font}; font-size: {fitted.size *
          scale}px; line-height: 0.8; {boxed
          ? ''
          : `-webkit-text-stroke: ${2 * STROKE * scale}px #000; paint-order: stroke fill;`}"
      >
        {#each fitted.lines as line, i (i)}
          <span>{line}</span>
        {/each}
      </div>
    {/if}
  </div>
</figure>
