<script lang="ts">
  // The Text tab of the editor (#131): hook, subtitles and the times of the words at the playhead.
  // Hook and subtitles are moved up and down in the monitor (#305); here they go back to the
  // default height.
  import type { ReviewWord } from '../api';
  import { t } from '../i18n/index.svelte';
  import type { HookTimes } from './edit/hook';
  import { moveWord, wordsText } from '../vods/review';

  let {
    hook = $bindable(),
    text = $bindable(),
    timed = $bindable(),
    hookY = $bindable(),
    hookTimes = $bindable(),
    subtitleY = $bindable(),
    playhead = $bindable(),
    start,
    end,
    words,
    chunks,
    shownChunk,
    editable,
    hookOff,
    subtitlesOff,
  }: {
    hook: string;
    text: string;
    /** The words with their edited times; `text` comes on top. */
    timed: ReviewWord[];
    /** Centres moved by hand (#225); null takes the settings. */
    hookY: number | null;
    /** When the hook shows (#313); set on the timeline. */
    hookTimes: HookTimes;
    subtitleY: number | null;
    /** VOD seconds. */
    playhead: number;
    start: number;
    end: number;
    /** The words as they will be rendered. */
    words: ReviewWord[];
    chunks: ReviewWord[][];
    /** Index of the part of the subtitles at the playhead. */
    shownChunk: number;
    /** The stored clip is loaded: subtitles and heights can be changed. */
    editable: boolean;
    /** Switched off in the settings. */
    hookOff: boolean;
    subtitlesOff: boolean;
  } = $props();

  const goToChunk = (n: number) => (playhead = chunks[n]?.[0]?.start ?? playhead);
  /** Index of the first word of the shown chunk. */
  const firstWord = $derived(chunks.slice(0, shownChunk).reduce((n, c) => n + c.length, 0));
  const fromStart = (seconds: number) => (seconds - start).toFixed(2);

  /** `input` holds seconds from the clip start; it shows the time the word really got. */
  function moved(i: number, edge: 'start' | 'end', input: HTMLInputElement) {
    timed = moveWord(words, i, edge, start + input.valueAsNumber, { start, end });
    text = wordsText(timed);
    input.value = fromStart(words[i]?.[edge] ?? start);
    // A new pause can put the word into another part: keep showing the word.
    playhead = words[i]?.start ?? playhead;
  }
</script>

<div class="flex max-w-2xl flex-col gap-3">
  <label class="flex flex-col gap-1 text-xs">
    <span class="text-fg-muted">{t('clips.edit.hook')}</span>
    <input class="input text-sm" maxlength="60" bind:value={hook} />
  </label>
  {#if editable}
    <label class="flex flex-col gap-1 text-xs">
      <span class="text-fg-muted">{t('clips.edit.subtitles')}</span>
      <textarea class="input min-h-28 text-sm" bind:value={text}></textarea>
    </label>
  {/if}
  {#if chunks[shownChunk]}
    <fieldset class="flex flex-col gap-1 text-xs">
      <legend class="text-fg-muted pb-1">{t('clips.edit.timing')}</legend>
      <div class="flex items-center gap-2 text-xs">
        <button
          type="button"
          class="btn-secondary px-2"
          aria-label={t('clips.edit.chunk_prev')}
          disabled={shownChunk === 0}
          onclick={() => goToChunk(shownChunk - 1)}
        >
          ‹
        </button>
        <span class="text-fg-muted tabular-nums">
          {t('clips.edit.chunk', { n: shownChunk + 1, of: chunks.length })}
        </span>
        <button
          type="button"
          class="btn-secondary px-2"
          aria-label={t('clips.edit.chunk_next')}
          disabled={shownChunk >= chunks.length - 1}
          onclick={() => goToChunk(shownChunk + 1)}
        >
          ›
        </button>
      </div>
      {#each chunks[shownChunk] ?? [] as word, n (firstWord + n)}
        <div class="flex items-center gap-2">
          <span class="text-fg min-w-0 flex-1 truncate">{word.word.trim()}</span>
          {#each ['start', 'end'] as const as edge (edge)}
            <input
              type="number"
              step="0.05"
              class="input w-20 text-center font-mono text-xs"
              data-word={edge === 'start' ? firstWord + n : undefined}
              aria-label={t(`clips.edit.word_${edge}`, { word: word.word.trim() })}
              value={fromStart(word[edge])}
              onchange={(e) => moved(firstWord + n, edge, e.currentTarget)}
            />
          {/each}
        </div>
      {/each}
    </fieldset>
  {/if}
  {#if hookOff}
    <p class="text-fg-muted text-xs">{t('settings.hook_preview.off')}</p>
  {/if}
  {#if subtitlesOff && editable}
    <p class="text-fg-muted text-xs">{t('settings.preview.off')}</p>
  {/if}
  {#if editable && !(hookOff && subtitlesOff)}
    <p class="text-fg-muted text-xs">{t('clips.edit.heights')}</p>
  {/if}
  <div class="flex flex-wrap gap-2">
    {#if hookY !== null}
      <button type="button" class="btn-secondary px-2 text-xs" onclick={() => (hookY = null)}>
        {t('clips.edit.hook_height_reset')}
      </button>
    {/if}
    {#if hookTimes.start !== null || hookTimes.end !== null}
      <button
        type="button"
        class="btn-secondary px-2 text-xs"
        onclick={() => (hookTimes = { start: null, end: null })}
      >
        {t('clips.hook.whole')}
      </button>
    {/if}
    {#if subtitleY !== null}
      <button type="button" class="btn-secondary px-2 text-xs" onclick={() => (subtitleY = null)}>
        {t('clips.edit.subtitle_height_reset')}
      </button>
    {/if}
  </div>
</div>
