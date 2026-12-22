<script lang="ts">
  // The subtitle track of the timeline (#312): each part of the subtitles as a block. Dragging the
  // edges, or the arrow keys on them, moves the start and end of the words; a click opens the word
  // in the Text tab.
  import type { ReviewWord } from '../api';
  import { t } from '../i18n/index.svelte';
  import { capturePointer } from '../pointer';
  import { dragWord, formatTime, wordsText } from '../vods/review';
  import { FRAME, snap } from './edit/segments';

  type Edge = 'start' | 'end';

  let {
    chunks,
    clip,
    playhead,
    targets,
    tolerance,
    pxPerSecond,
    pct,
    at,
    inView,
    onwords,
    onopen,
  }: {
    /** The words, by the part of the subtitles they are shown in. */
    chunks: ReviewWord[][];
    clip: { start: number; end: number };
    /** VOD seconds. */
    playhead: number;
    /** VOD seconds the edges snap to. */
    targets: number[];
    /** How close an edge has to come to snap, in seconds. */
    tolerance: () => number;
    pxPerSecond: number;
    /** Place of a VOD second on the track. */
    pct: (seconds: number) => number;
    /** VOD second under the pointer. */
    at: (clientX: number) => number;
    inView: (a: number, b: number) => boolean;
    onwords: (words: ReviewWord[]) => void;
    /** Opens the word with this index for editing. */
    onopen: (word: number) => void;
  } = $props();

  /** Narrower words show no edges inside their part, narrower parts none but at the playhead. */
  const MIN_PX = 20;

  let track: HTMLElement | undefined = $state();
  /** With the words as they were when it began: a neighbour pushed away comes back. */
  let drag = $state.raw<{ i: number; edge: Edge; words: ReviewWord[] } | null>(null);
  /** The edge with the focus stays, also when it comes to touch the next word. */
  let focused = $state('');

  const roomy = (w: ReviewWord) => (w.end - w.start) * pxPerSecond >= MIN_PX;
  const words = $derived(chunks.flat());
  /** Each part with the index of its first word. */
  const parts = $derived.by(() => {
    let first = 0;
    return chunks.flatMap((c) => {
      const [a, b] = [c[0], c.at(-1)];
      if (!a || !b) return [];
      const part = { first, last: first + c.length - 1, start: a.start, end: b.end, text: c };
      first += c.length;
      return [part];
    });
  });
  /** The edges to drag: the outer ones of each part, and between its words where there is room. */
  const edges = $derived(
    parts
      .filter((p) => inView(p.start, p.end))
      .flatMap((p) => {
        const active = playhead >= p.start - 1e-6 && playhead < p.end;
        return p.text.flatMap((word, n) => {
          const i = p.first + n;
          const next = p.text[n + 1];
          const room = roomy(word);
          const wide = active || !pxPerSecond || (p.end - p.start) * pxPerSecond >= MIN_PX;
          return (['start', 'end'] as const)
            .filter((edge) => {
              if (focused === `${i} ${edge}`) return true;
              if (edge === 'start') return (n === 0 && wide) || room;
              return next ? room && next.start > word.end + 1e-6 : wide;
            })
            .map((edge) => ({ key: `${i} ${edge}`, i, edge, word, active }));
        });
      }),
  );

  function down(i: number, edge: Edge, e: PointerEvent) {
    e.preventDefault();
    e.stopPropagation();
    drag = { i, edge, words };
    capturePointer(track, e.pointerId);
    (e.currentTarget as HTMLElement).focus();
  }

  function dragged(e: PointerEvent) {
    if (!drag) return;
    const to = at(e.clientX);
    const value = e.altKey ? to : snap(to, targets, tolerance());
    onwords(dragWord(drag.words, drag.i, drag.edge, value, clip));
  }

  function key(i: number, edge: Edge, value: number, e: KeyboardEvent) {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const by = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[e.key];
    if (!by) return;
    e.preventDefault(); // not the timeline's keys
    onwords(dragWord(words, i, edge, value + by * (e.shiftKey ? 1 : FRAME), clip));
  }

  /** The word under the pointer; the first one of the part when opened with the keyboard. */
  function open(part: (typeof parts)[number], e: MouseEvent) {
    const s = e.detail ? at(e.clientX) : part.start;
    const n = part.text.filter((w) => w.start <= s).length;
    onopen(part.first + Math.max(0, n - 1));
  }
</script>

<div
  bind:this={track}
  class="border-line relative h-6 touch-none border-b select-none"
  role="presentation"
  onpointermove={dragged}
  onpointerup={() => (drag = null)}
  onpointercancel={() => (drag = null)}
>
  {#each parts as p (p.first)}
    {#if inView(p.start, p.end)}
      <button
        type="button"
        class="bg-accent/25 hover:bg-accent/40 absolute inset-y-1 truncate rounded-sm px-1 text-left text-[10px]"
        style:left="{pct(p.start)}%"
        style:width="{Math.max(0.3, pct(p.end) - pct(p.start))}%"
        title={wordsText(p.text)}
        aria-label={wordsText(p.text)}
        tabindex="-1"
        onclick={(e) => open(p, e)}
      >
        {#if p.text.every(roomy)}
          <!-- Each word over its own time, clear of the edges -->
          {#each p.text as w, n (n)}
            <span
              class="absolute inset-y-0 truncate pl-1.5"
              style:left="{((w.start - p.start) / (p.end - p.start)) * 100}%"
              style:width="{((w.end - w.start) / (p.end - p.start)) * 100}%"
            >
              {w.word.trim()}
            </span>
          {/each}
        {:else}
          {wordsText(p.text)}
        {/if}
      </button>
    {/if}
  {/each}
  {#each edges as { key: id, i, edge, word, active } (id)}
    <div
      role="slider"
      tabindex={active ? 0 : -1}
      aria-label={t(`clips.subtitle.${edge}`, { word: word.word.trim() })}
      aria-valuemin={clip.start}
      aria-valuemax={clip.end}
      aria-valuenow={word[edge]}
      aria-valuetext={formatTime(word[edge])}
      class="bg-accent absolute inset-y-1 w-1 cursor-ew-resize rounded-sm outline-offset-2 {edge ===
      'end'
        ? '-translate-x-full'
        : ''} {drag?.i === i && drag.edge === edge ? 'ring-fg ring-2' : ''}"
      style:left="{pct(word[edge])}%"
      onpointerdown={(e) => down(i, edge, e)}
      onkeydown={(e) => key(i, edge, word[edge], e)}
      onfocus={() => (focused = id)}
      onblur={() => (focused = '')}
    ></div>
  {/each}
</div>
