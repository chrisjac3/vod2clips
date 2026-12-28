<script lang="ts">
  import { createDrag } from './drag.svelte';
  import { assToHex } from './fields';

  type Subtitles = {
    enabled?: boolean;
    font?: string;
    size?: number;
    y?: number;
    color?: string;
    highlight_color?: string;
    outline?: number;
    uppercase?: boolean;
    words_per_chunk?: number;
  };

  let {
    subtitles,
    splitHeight,
    family,
    sample,
    spoken = 1,
    label,
    offLabel,
    background = null,
    y = $bindable(null),
    moveLabel = '',
  }: {
    subtitles: Subtitles;
    /** Height of the facecam part in the split layout, for orientation. */
    splitHeight: number;
    /** CSS family of the loaded font file, or null for the browser's fallback. */
    family: string | null;
    /** Example words; as many as `words_per_chunk` are shown. */
    sample: string;
    /** Index of the highlighted word. */
    spoken?: number | undefined;
    label: string;
    /** Shown on the preview while subtitles are off. */
    offLabel: string;
    /** A frame of a clip (`data:` URL) to draw on instead of the plain background (#165); `transparent`
     * over the editor's live preview (#292). */
    background?: string | null;
    /** Centre of the subtitles moved by hand (#225); null takes `subtitles.y`. */
    y?: number | null;
    /** Makes the subtitles draggable up and down (#225); the slider's name. */
    moveLabel?: string;
  } = $props();

  const WIDTH = 216; // preview width in px; the video is 1080×1920
  const scale = WIDTH / 1080;
  /** libass wraps a chunk centred at x=540 within the frame minus the style's 60 px margins. */
  const WRAP_WIDTH = (1080 - 2 * 60) * scale;
  const off = $derived(subtitles.enabled === false);

  /** ASS alpha (00 opaque … FF transparent) as CSS opacity. */
  const opacity = (ass: string | undefined) =>
    1 - parseInt(/^&H([0-9a-f]{2})/i.exec(ass ?? '')?.[1] ?? '00', 16) / 255;

  const words = $derived.by(() => {
    const all = sample.split(/\s+/).filter(Boolean);
    const n = Math.max(1, Math.min(subtitles.words_per_chunk ?? 2, all.length));
    return all.slice(0, n).map((w) => (subtitles.uppercase === false ? w : w.toUpperCase()));
  });
  const highlighted = $derived(Math.min(spoken, words.length - 1));
  // libass sizes fonts by their full line height, CSS by the em box: about 0.8 of it.
  const fontPx = $derived((subtitles.size ?? 140) * scale * 0.8);
  const outlinePx = $derived((subtitles.outline ?? 0) * scale * 2);
  const centre = $derived(y ?? subtitles.y ?? 1150);
  const half = $derived(Math.ceil((subtitles.size ?? 140) / 2));
  const drag = createDrag(
    () => centre,
    (v) => (y = v),
    () => [half, 1920 - half],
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
      <span
        data-testid="subtitles"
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
        class="absolute left-1/2 -translate-x-1/2 -translate-y-1/2 text-center [text-wrap:balance] {moveLabel
          ? 'pointer-events-auto cursor-ns-resize touch-none outline-offset-2'
          : 'pointer-events-none'}"
        style="top: {centre *
          scale}px; width: max-content; max-width: {WRAP_WIDTH}px; font-family: {family
          ? `'${family}', `
          : ''}Impact, sans-serif; font-size: {fontPx}px; line-height: 1; -webkit-text-stroke: {outlinePx}px #000; paint-order: stroke fill; text-shadow: {2 *
          scale}px {2 * scale}px 0 rgb(0 0 0 / 0.6);"
      >
        {#each words as word, i (i)}
          <span
            style="color: {assToHex(
              i === highlighted ? (subtitles.highlight_color ?? '') : (subtitles.color ?? ''),
            )}; opacity: {opacity(i === highlighted ? subtitles.highlight_color : subtitles.color)}"
          >
            {word}
          </span>{i < words.length - 1 ? ' ' : ''}
        {/each}
      </span>
    {/if}
  </div>
</figure>
