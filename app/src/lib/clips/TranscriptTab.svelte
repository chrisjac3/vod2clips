<script lang="ts">
  // The Transcript tab of the editor (#311): cut the clip by its words. A click moves the playhead
  // to a word, Delete cuts the selected words out of the video; the subtitle text stays as it is.
  import type { ReviewWord } from '../api';
  import { t } from '../i18n/index.svelte';
  import { segments, type SegmentEdit } from './edit/segments';
  import { cutWords, fillers, isCut, restoreWords, runs, wordRange } from './edit/words';

  let {
    edit,
    words,
    language,
    playhead = $bindable(),
    onedit,
  }: {
    edit: SegmentEdit;
    words: ReviewWord[];
    /** Language of the speech, from the settings. */
    language: string;
    /** VOD seconds. */
    playhead: number;
    onedit: (edit: SegmentEdit) => void;
  } = $props();

  /** The selection: from the word clicked first to the one clicked or moved to last. */
  let anchor = $state(0);
  let focus = $state(0);
  let chosen = $state(false);
  let note = $state('');
  /** The filler words are marked and wait for a yes. */
  let asking = $state(false);
  let list: HTMLElement | undefined = $state();

  const segs = $derived(segments(edit));
  const cut = $derived(words.map((w) => isCut(segs, w)));
  const current = $derived(words.findIndex((w) => playhead >= w.start && playhead < w.end));
  const selected = $derived.by(() => {
    if (!chosen) return [];
    const [a, b] = [Math.min(anchor, focus), Math.max(anchor, focus)];
    return words.flatMap((_, i) => (i >= a && i <= b ? [i] : []));
  });
  const cuttable = $derived(selected.filter((i) => !cut[i]));
  const restorable = $derived(selected.filter((i) => cut[i]));
  /** Those that can go: long enough for a cut and still in the clip. */
  const found = $derived(
    fillers(words, language).filter((i) => !cut[i] && wordRange(words, i, i) !== null),
  );
  const seconds = $derived(
    runs(found).reduce((n, [a, b]) => {
      const [from, to] = wordRange(words, a, b) ?? [0, 0];
      return n + to - from;
    }, 0),
  );

  function pick(i: number, extend: boolean) {
    if (!extend || !chosen) anchor = i;
    focus = i;
    chosen = true;
    note = '';
    playhead = words[i]?.start ?? playhead;
  }

  function remove(which: number[]) {
    const next = cutWords(edit, words, which);
    note = segments(next).flat().join() === segs.flat().join() ? t('clips.words.too_short') : '';
    onedit(next);
  }

  function key(e: KeyboardEvent) {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const by = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
    if (by) {
      const to = Math.min(Math.max(focus + by, 0), words.length - 1);
      pick(to, e.shiftKey);
      list?.querySelectorAll('button')[to]?.focus();
    } else if (e.key === 'Delete' || e.key === 'Backspace') {
      if (cuttable.length) remove(cuttable);
    } else return;
    e.preventDefault(); // not the timeline's keys
  }
</script>

<div class="flex max-w-3xl flex-col gap-3">
  <p class="text-fg-muted text-xs">{t('clips.words.help')}</p>
  <div class="flex flex-wrap items-center gap-2 text-xs">
    <button
      type="button"
      class="btn-secondary px-2"
      disabled={!cuttable.length}
      onclick={() => remove(cuttable)}
    >
      {t('clips.words.cut')}
    </button>
    <button
      type="button"
      class="btn-secondary px-2"
      disabled={!restorable.length}
      onclick={() => onedit(restoreWords(edit, words, restorable))}
    >
      {t('clips.words.restore')}
    </button>
    {#if asking && found.length}
      <button
        type="button"
        class="btn-primary ml-auto px-2"
        onclick={() => {
          remove(found);
          asking = false;
        }}
      >
        {t('clips.words.fillers_cut', { n: found.length, s: seconds.toFixed(1) })}
      </button>
      <button type="button" class="btn-secondary px-2" onclick={() => (asking = false)}>
        {t('clips.words.fillers_keep')}
      </button>
    {:else}
      <button
        type="button"
        class="btn-secondary ml-auto px-2"
        onclick={() => {
          asking = found.length > 0;
          note = asking ? '' : t('clips.words.fillers_none');
        }}
      >
        {t('clips.words.fillers')}
      </button>
    {/if}
  </div>
  {#if note}
    <p role="status" class="text-fg-muted text-xs">{note}</p>
  {/if}
  <div
    bind:this={list}
    role="toolbar"
    aria-label={t('clips.edit.tab.transcript')}
    tabindex="-1"
    class="text-sm leading-7 select-none"
    onkeydown={key}
  >
    {#each words as w, i (i)}
      <button
        type="button"
        tabindex={i === Math.min(focus, words.length - 1) ? 0 : -1}
        aria-pressed={selected.includes(i)}
        aria-current={i === current ? 'true' : undefined}
        aria-label={cut[i] ? t('clips.words.is_cut', { word: w.word.trim() }) : undefined}
        class="rounded px-1 {cut[i] ? 'text-fg-muted line-through' : ''} {selected.includes(i)
          ? 'bg-accent/50'
          : asking && found.includes(i)
            ? 'bg-warning/40'
            : 'hover:bg-surface-2'} {i === current ? 'ring-accent ring-1' : ''}"
        onclick={(e) => pick(i, e.shiftKey)}
      >
        {w.word.trim()}
      </button>
    {:else}
      <p class="text-fg-muted text-xs">{t('clips.words.none')}</p>
    {/each}
  </div>
</div>
