<script lang="ts">
  import { convertFileSrc } from '@tauri-apps/api/core';
  import { onMount, tick } from 'svelte';
  import { SvelteMap, SvelteSet } from 'svelte/reactivity';

  import {
    assetNames,
    assetPaths,
    assetsApi,
    DISCARD_REASONS,
    errorText,
    reviewApi,
    setupApi,
    vodsApi,
    type ReviewClip,
    type ReviewWord,
    type TwitchMoment,
    type Vod,
  } from '../api';
  import { listen } from '../clips/listen.svelte';
  import MusicSelect from '../clips/MusicSelect.svelte';
  import { effectsFrom, placeEffects } from '../clips/edit/pauses';
  import SfxList from '../clips/SfxList.svelte';
  import UnsavedGuard from '../components/UnsavedGuard.svelte';
  import { t } from '../i18n/index.svelte';
  import { shakeInvalid } from '../motion';
  import { combination, partsOf } from './combine';
  import CombineNote from './CombineNote.svelte';
  import { queue } from './queue.svelte';
  import { toast } from '../toast.svelte';
  import { formatTime, madeBefore, parseTime, retext, wordsText } from './review';

  let { vod, onclose }: { vod: Vod; onclose: (notice?: string) => void } = $props();

  let clips = $state<ReviewClip[]>([]);
  /** Drafts of the time fields and subtitle texts, so typing is not reformatted. */
  let times = $state<{ start: string; end: string }[]>([]);
  let texts = $state<string[]>([]);
  /** The subtitle words as loaded. The text is compared with these and not with what was typed so
   * far, or a word deleted and typed again would lose its time. */
  let loadedWords: ReviewWord[][] = [];
  /** Words in the parts cut out: they are not in the text, but the editor can bring them back. */
  let cutWords: ReviewWord[][] = [];
  /** The sound effects in VOD seconds: they stay on their moment when the start changes, also
   * while it is typed (#440). */
  let placedSfx: ReviewClip['sfx'][] = [];
  /** Clips (0-based) changed since they were loaded or saved. */
  const changed = new SvelteSet<number>();
  /** Those changed since the view was opened, saved or not: a finished VOD can render them again. */
  const unrendered = new SvelteSet<number>();
  /** Not the ones that are now part of a combined clip (#555). */
  const toRender = $derived(
    [...unrendered].filter((i) => !clips[i]?.discarded).sort((a, b) => a - b),
  );
  let guard = $state<UnsavedGuard>();
  let music = $state<string[]>([]);
  /** Files of the tracks and effects, for listening (#223). */
  let paths = $state<Record<string, string>>({});
  let sfx = $state<string[]>([]);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state('');
  /** Moments of this VOD the user already made from Twitch clips (#328). */
  let moments = $state<TwitchMoment[]>([]);
  let momentsKnown = false;
  let showDuplicates = $state(false);
  const duplicates = $derived(clips.filter((c) => c.discarded && c.duplicate).length);

  type PreviewState =
    | { state: 'loading' }
    | { state: 'error'; message: string }
    | { state: 'ready'; src: string; offset: number };
  const previews = new SvelteMap<number, PreviewState>();

  const inReview = $derived(vod.status === 'review');
  const active = $derived(vod.status === 'running' || vod.status === 'queued');
  const invalid = $derived(
    clips.map((c, i) => {
      const start = parseTime(times[i]?.start ?? '');
      const end = parseTime(times[i]?.end ?? '');
      return start == null || end == null || end <= start || c.sfx.some((s) => s.at >= end - start);
    }),
  );
  const anyInvalid = $derived(invalid.some(Boolean));

  /** Previews prepared at the same time: without a local VOD each is a section download (#219). */
  const PRELOAD = 2;
  let preloading = 0;
  /** Clips whose preview was started without a click; an edited clip waits for one. */
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- bookkeeping, nothing shows it
  const tried = new Set<number>();

  /** Prepare the previews of the kept clips in the background, a few at a time (#219). */
  function preload() {
    while (preloading < PRELOAD) {
      const i = clips.findIndex((c, k) => !c.discarded && !invalid[k] && !tried.has(k));
      if (i < 0) return;
      tried.add(i);
      if (previews.has(i)) continue;
      preloading++;
      void showPreview(i).finally(() => {
        preloading--;
        preload();
      });
    }
  }

  /** Discard what was already made from a Twitch clip, but nothing the user has touched (#328).
   * A duplicate whose Twitch clip failed or was deleted since comes back. */
  function dropDuplicates() {
    if (!inReview || !momentsKnown) return;
    clips.forEach((c, i) => {
      if (changed.has(i)) return;
      const made = !!madeBefore(c, moments);
      if (c.duplicate ? made : c.duplicate != null || c.discarded || !made) return;
      c.discarded = made;
      c.duplicate = made || null;
    });
  }

  async function loadMoments() {
    try {
      moments = await reviewApi.twitchMoments(vod.id);
      momentsKnown = true;
      // While saving, the clips are about to be loaded again
      if (loading || busy) return;
      dropDuplicates();
      preload();
    } catch {
      // Only a help: without it every clip is shown.
    }
  }

  function show(next: ReviewClip[]) {
    tried.clear();
    clips = next;
    times = next.map((c) => ({ start: formatTime(c.start), end: formatTime(c.end) }));
    const cut = (c: ReviewClip, w: ReviewWord) =>
      (c.removed ?? []).some(([a, b]) => w.start >= a && w.start < b);
    loadedWords = next.map((c) => c.words.filter((w) => !cut(c, w)));
    cutWords = next.map((c) => c.words.filter((w) => cut(c, w)));
    texts = loadedWords.map(wordsText);
    placedSfx = next.map((c) => placeEffects(c.sfx, c.start));
    changed.clear();
    dropDuplicates();
  }

  async function load() {
    loading = true;
    error = '';
    try {
      const [loaded, assets] = await Promise.all([
        reviewApi.load(vod.id),
        assetsApi.list().catch(() => null),
      ]);
      show(loaded);
      preload();
      if (assets) {
        music = assetNames(assets, 'music');
        paths = assetPaths(assets);
        sfx = assetNames(assets, 'sfx');
      }
    } catch (e) {
      error = errorText(e);
    } finally {
      loading = false;
    }
  }

  function touch(i: number) {
    changed.add(i);
    unrendered.add(i);
  }

  async function showPreview(i: number) {
    const clip = clips[i];
    if (!clip) return;
    const { start, end } = clip;
    previews.set(i, { state: 'loading' });
    // Times changed while it loaded: that preview shows the old range
    const current = () => clips[i]?.start === start && clips[i]?.end === end;
    try {
      const p = await reviewApi.preview(vod.id, i + 1, start, end);
      // A media fragment starts at the clip and stops at its end
      if (current())
        previews.set(i, {
          state: 'ready',
          src: `${convertFileSrc(p.file)}#t=${p.start},${p.end}`,
          offset: start - p.start,
        });
    } catch (e) {
      if (current()) previews.set(i, { state: 'error', message: errorText(e) });
    }
  }

  /** The preview jumps over what is cut out, as the finished clip does. */
  function skipCut(video: HTMLVideoElement, clip: ReviewClip, offset: number) {
    const at = video.currentTime + offset;
    const cut = clip.removed?.find(([a, b]) => at >= a && at < b - 0.05);
    if (cut) video.currentTime = cut[1] - offset;
  }

  /** Start and end are refused together: an end before the start is marked on the end. */
  const onTimeLeft = (e: Event) => shakeInvalid((e.currentTarget as HTMLElement).closest('.grid'));

  function setTime(i: number, key: 'start' | 'end', value: string) {
    const clip = clips[i];
    const draft = times[i];
    if (!clip || !draft) return;
    previews.delete(i); // shows the old range
    draft[key] = value;
    const seconds = parseTime(value);
    if (seconds != null) {
      clip[key] = seconds;
      if (key === 'start') clip.sfx = effectsFrom(placedSfx[i] ?? [], seconds);
      clip.cut_seconds = null; // planned for the old range; the render plans the cuts again
    }
    touch(i);
  }

  function setEffects(i: number) {
    const clip = clips[i];
    if (!clip) return;
    placedSfx[i] = placeEffects($state.snapshot(clip.sfx), clip.start, placedSfx[i]);
    touch(i);
  }

  function setText(i: number, value: string) {
    const clip = clips[i];
    if (!clip) return;
    texts[i] = value;
    const words = retext(loadedWords[i] ?? [], value, clip.start, clip.end);
    clip.words = [...words, ...(cutWords[i] ?? [])].sort((a, b) => a.start - b.start);
    clip.words_edited = true;
    touch(i);
  }

  function useTranscript(i: number) {
    const clip = clips[i];
    if (!clip) return;
    clip.words_edited = false;
    touch(i);
  }

  const kept = $derived(clips.filter((c) => !c.discarded).length);

  function toggleDiscard(i: number) {
    const clip = clips[i];
    if (!clip) return;
    clip.discarded = !clip.discarded;
    clip.discard_reason = null;
    // From now on it is the user's decision
    if (clip.duplicate) clip.duplicate = false;
    touch(i);
    preload();
  }

  /** Clips (0-based) marked to be combined (#555). */
  const marked = new SvelteSet<number>();
  const toCombine = $derived(
    clips.flatMap((clip, i) => (marked.has(i) && !clip.discarded ? [{ clip, n: i + 1 }] : [])),
  );
  const partOf = $derived(partsOf(clips));
  const canCombine = $derived(clips.filter((c) => !c.discarded).length > 1);
  /** `clip_max_seconds`, 0 until known. */
  let longest = $state(0);

  /** Save what is open, change which clips are combined, and show the new selection. */
  async function recombine(change: () => Promise<unknown>) {
    if (changed.size && !(await save())) return;
    busy = true;
    error = '';
    try {
      await change();
      marked.clear();
      show(await reviewApi.load(vod.id));
      preload();
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  async function combine() {
    let number = 0;
    await recombine(async () => {
      number = await reviewApi.combine(
        vod.id,
        toCombine.map((c) => c.n),
      );
      unrendered.add(number - 1);
      toast(t('combine.done', { n: number }));
    });
    await tick();
    if (number) document.getElementById(`clip-${number}`)?.scrollIntoView?.({ block: 'center' });
  }

  const takeApart = (i: number) =>
    recombine(async () => {
      await reviewApi.split(vod.id, i + 1);
      unrendered.delete(i);
      previews.delete(i);
      toast(t('combine.undone'));
    });

  async function save(): Promise<boolean> {
    busy = true;
    error = '';
    // A clip the user worked on stays as they left it, also after it is loaded again (#328)
    for (const i of changed) {
      const clip = clips[i];
      if (clip) clip.duplicate ??= false;
    }
    try {
      await reviewApi.save(vod.id, $state.snapshot(clips));
      show(await reviewApi.load(vod.id));
      preload();
      return true;
    } catch (e) {
      error = errorText(e);
      return false;
    } finally {
      busy = false;
    }
  }

  async function saveOnly() {
    const done = await save();
    if (done) toast(t('review.saved'));
    return done;
  }

  async function render(indices: number[] | null) {
    if (!(await save())) return;
    try {
      queue.jobs = indices
        ? await vodsApi.renderClips(
            vod.id,
            indices.map((i) => i + 1),
          )
        : await vodsApi.enqueue([vod.id], false);
      onclose(indices ? t('review.queued_clips', { n: indices.length }) : t('review.queued_all'));
    } catch (e) {
      error = errorText(e);
    }
  }

  onMount(() => {
    void load();
    void loadMoments();
    setupApi
      .settingsLoad()
      .then((s) => (longest = Number(s.config.pipeline.clip_max_seconds ?? 0)))
      .catch(() => {}); // only for the note about the length
    return () => listen.stop();
  });
</script>

<div class="flex flex-col gap-4">
  <div class="flex flex-wrap items-center gap-3">
    <button type="button" class="btn-secondary" onclick={() => guard?.leave(onclose)}>
      {t('review.back')}
    </button>
    <div class="min-w-0 flex-1">
      <h2 class="text-fg truncate text-base font-semibold">
        {t('review.title', { title: vod.title || vod.id })}
      </h2>
      <p class="text-fg-muted text-xs">
        {inReview ? t('review.help.review') : t('review.help.done')}
      </p>
    </div>
    <button
      type="button"
      class="btn-secondary"
      disabled={busy || loading || anyInvalid || changed.size === 0}
      onclick={saveOnly}
    >
      {t('review.save')}
    </button>
    {#if inReview}
      <button
        type="button"
        class="btn-primary"
        disabled={busy || loading || anyInvalid || kept === 0}
        onclick={() => render(null)}
      >
        {kept < clips.length ? t('review.render_kept', { n: kept }) : t('review.render_all')}
      </button>
    {:else}
      <button
        type="button"
        class="btn-primary"
        disabled={busy || loading || anyInvalid || active || toRender.length === 0}
        onclick={() => render(toRender)}
      >
        {t('review.render_changed', { n: toRender.length })}
      </button>
    {/if}
  </div>

  <UnsavedGuard
    bind:this={guard}
    dirty={changed.size > 0}
    canSave={!busy && !anyInvalid}
    onsave={saveOnly}
  />

  {#if error}
    <p role="alert" class="text-danger text-sm break-words">{error}</p>
  {/if}

  {#if loading}
    <p class="text-fg-muted text-sm">{t('review.loading')}</p>
  {:else if clips.length === 0 && !error}
    <p class="text-fg-muted text-sm">{t('review.none')}</p>
  {/if}

  {#if duplicates > 0}
    <div class="flex flex-wrap items-center gap-3">
      <p role="status" class="text-fg-muted text-sm">
        {t('review.duplicates', { n: duplicates })}
      </p>
      <button
        type="button"
        class="btn-secondary"
        aria-pressed={showDuplicates}
        onclick={() => (showDuplicates = !showDuplicates)}
      >
        {showDuplicates ? t('review.duplicates.hide') : t('review.duplicates.show')}
      </button>
    </div>
  {/if}

  {#if toCombine.length > 0}
    {const chosen = $derived(toCombine.map((c) => c.clip))}
    <div
      role="toolbar"
      aria-label={t('combine.do')}
      class="bg-surface-2 border-line sticky top-0 z-10 flex flex-wrap items-center gap-3 rounded-lg border px-3 py-2"
    >
      <div class="flex min-w-0 flex-1 flex-col gap-1">
        <span class="text-fg text-sm">{t('combine.marked', { n: toCombine.length })}</span>
        {#if toCombine.length > 1}
          <CombineNote clips={chosen} numbers={toCombine.map((c) => c.n)} max={longest} />
        {/if}
      </div>
      <button
        type="button"
        class="btn-primary"
        disabled={busy ||
          active ||
          anyInvalid ||
          toCombine.length < 2 ||
          !!combination(chosen).problem}
        onclick={combine}
      >
        {t('combine.do')}
      </button>
      <button type="button" class="btn-secondary" onclick={() => marked.clear()}>
        {t('combine.clear')}
      </button>
    </div>
  {/if}

  {#each clips as clip, i (i)}
    {const preview = $derived(previews.get(i))}
    {const combined = $derived(!!clip.combined_from?.length)}
    {const whole = $derived(partOf.get(i))}
    <section
      id="clip-{i + 1}"
      hidden={clip.discarded && (combined || (!!clip.duplicate && !whole && !showDuplicates))}
      class={[
        'bg-surface-2 flex flex-col gap-3 rounded-lg p-4 [&[hidden]]:hidden',
        { 'opacity-60': clip.discarded },
      ]}
      aria-label={t('review.clip', { n: i + 1 })}
    >
      <div class="flex flex-wrap items-center gap-3">
        <span class="text-fg-muted w-8 text-sm font-semibold">
          {String(i + 1).padStart(2, '0')}
        </span>
        <input
          class="input min-w-48 flex-1"
          aria-label={t('review.field.title')}
          value={clip.title}
          oninput={(e) => {
            clip.title = e.currentTarget.value;
            touch(i);
          }}
        />
        {#if canCombine && !clip.discarded}
          <label class="text-fg-muted flex items-center gap-2 text-xs">
            <input
              type="checkbox"
              class="accent-accent size-4"
              aria-label={t('combine.mark', { n: i + 1 })}
              disabled={busy || active}
              checked={marked.has(i)}
              onchange={() => (marked.has(i) ? marked.delete(i) : marked.add(i))}
            />
            {t('combine.short')}
          </label>
        {/if}
        {#if changed.has(i)}
          <span class="text-warning text-xs">{t('review.changed')}</span>
        {/if}
      </div>

      <div class="grid items-start gap-4 md:grid-cols-[minmax(0,1fr)_13rem]">
        {#if clip.discarded}
          <div class="flex flex-col gap-2 text-xs">
            <p class="text-fg-muted">
              {#if whole}
                {t('combine.part', { n: whole })}
              {:else if clip.duplicate}
                {const made = $derived(madeBefore(clip, moments))}
                {made ? t('review.duplicate_of', { title: made.title }) : t('review.duplicate')}
              {:else}
                {t('review.discarded')}
              {/if}
            </p>
            {#if inReview && !clip.duplicate && !whole}
              <div
                role="group"
                aria-label={t('review.discard_reason')}
                class="flex flex-wrap items-center gap-2"
              >
                <span class="text-fg-muted">{t('review.discard_reason')}</span>
                {#each DISCARD_REASONS as why (why)}
                  <button
                    type="button"
                    class={clip.discard_reason === why ? 'btn-primary' : 'btn-secondary'}
                    aria-pressed={clip.discard_reason === why}
                    disabled={busy}
                    onclick={() => {
                      clip.discard_reason = clip.discard_reason === why ? null : why;
                      touch(i);
                    }}
                  >
                    {t(`review.discard_reason.${why}`)}
                  </button>
                {/each}
              </div>
            {/if}
          </div>
        {:else}
          <div
            class="flex aspect-video max-h-80 w-full items-center justify-center overflow-hidden rounded-md bg-black"
          >
            {#if preview?.state === 'ready'}
              <!-- svelte-ignore a11y_media_has_caption -->
              <video
                class="h-full w-full"
                controls
                preload="metadata"
                src={preview.src}
                ontimeupdate={(e) => skipCut(e.currentTarget, clip, preview.offset)}
                aria-label={t('review.preview_player', { n: i + 1 })}
              ></video>
            {:else if preview?.state === 'loading'}
              <p role="status" class="max-w-sm px-4 text-center text-xs text-white/70">
                {t('review.preview_loading')}
              </p>
            {:else if preview?.state === 'error'}
              <div class="flex max-w-sm flex-col items-center gap-2 px-4 text-center">
                <p role="alert" class="text-danger text-xs break-words">{preview.message}</p>
                <button type="button" class="btn-secondary" onclick={() => showPreview(i)}>
                  {t('review.preview_retry')}
                </button>
              </div>
            {:else}
              <button
                type="button"
                class="btn-secondary"
                disabled={invalid[i]}
                onclick={() => showPreview(i)}
              >
                {t('review.preview')}
              </button>
            {/if}
          </div>
        {/if}
        <div class="flex flex-col gap-2">
          {#if combined}
            <button
              type="button"
              class="btn-secondary"
              disabled={busy || active || anyInvalid}
              onclick={() => takeApart(i)}
            >
              {t('combine.undo')}
            </button>
          {:else if inReview && !whole}
            <button
              type="button"
              class={clip.discarded ? 'btn-primary' : 'btn-secondary'}
              aria-pressed={!!clip.discarded}
              disabled={busy}
              onclick={() => toggleDiscard(i)}
            >
              {clip.discarded ? t('review.restore') : t('review.discard')}
            </button>
          {/if}
          {#if !inReview && !whole}
            <button
              type="button"
              class="btn-secondary"
              disabled={busy || active || invalid[i]}
              onclick={() => render([i])}
            >
              {t('review.render_one')}
            </button>
          {/if}
          {#if combined}
            <p class="text-fg-muted text-xs">
              {t('combine.from', { list: (clip.combined_from ?? []).join(', ') })}
              · {t('combine.length', { length: formatTime(combination([clip]).seconds) })}
            </p>
          {/if}
          {#if clip.reason}
            <p class="text-fg-muted text-xs">{t('review.reason', { reason: clip.reason })}</p>
          {/if}
        </div>
      </div>

      {#if !clip.discarded}
        <details
          class="border-line rounded-md border px-3"
          open={invalid[i] || undefined}
          data-now={invalid[i] || undefined}
        >
          <summary class="text-fg-muted hover:text-fg cursor-pointer py-2 text-sm">
            {t('review.edit')}
          </summary>
          <div class="flex flex-col gap-3 pb-3">
            <div class="grid grid-cols-[8rem_8rem_1fr] gap-3">
              <label class="flex flex-col gap-1 text-xs">
                <span class="text-fg-muted">{t('review.field.start')}</span>
                <input
                  class="input font-mono"
                  aria-invalid={parseTime(times[i]?.start ?? '') == null || undefined}
                  aria-describedby={invalid[i] ? `time-${i}-err` : undefined}
                  onchange={onTimeLeft}
                  value={times[i]?.start}
                  oninput={(e) => setTime(i, 'start', e.currentTarget.value)}
                />
              </label>
              <label class="flex flex-col gap-1 text-xs">
                <span class="text-fg-muted">{t('review.field.end')}</span>
                <input
                  class="input font-mono"
                  aria-invalid={invalid[i] || undefined}
                  aria-describedby={invalid[i] ? `time-${i}-err` : undefined}
                  onchange={onTimeLeft}
                  value={times[i]?.end}
                  oninput={(e) => setTime(i, 'end', e.currentTarget.value)}
                />
              </label>
              <label class="flex flex-col gap-1 text-xs">
                <span class="text-fg-muted">{t('review.field.hook')}</span>
                <input
                  class="input"
                  maxlength="60"
                  value={clip.hook}
                  oninput={(e) => {
                    clip.hook = e.currentTarget.value;
                    touch(i);
                  }}
                />
              </label>
            </div>
            {#if invalid[i]}
              <p id="time-{i}-err" class="text-danger text-xs">{t('review.invalid')}</p>
            {/if}

            <label class="flex flex-col gap-1 text-xs">
              <span class="text-fg-muted">
                {t('review.field.subtitles')}
                {#if clip.words_edited}
                  · {t('review.subtitles_edited')}
                  <button
                    type="button"
                    class="text-accent-text underline"
                    onclick={() => useTranscript(i)}
                  >
                    {t('review.use_transcript')}
                  </button>
                {/if}
              </span>
              <textarea
                class="input min-h-16 w-full text-sm"
                value={texts[i]}
                oninput={(e) => setText(i, e.currentTarget.value)}></textarea>
            </label>

            <label class="flex flex-col gap-1 text-xs">
              <span class="text-fg-muted">{t('review.field.caption')}</span>
              <textarea
                class="input min-h-12 w-full text-sm"
                value={clip.caption}
                oninput={(e) => {
                  clip.caption = e.currentTarget.value;
                  touch(i);
                }}></textarea>
            </label>

            <div class="flex flex-wrap items-start gap-6">
              <MusicSelect
                music={clip.music}
                noMusic={clip.no_music}
                tracks={music}
                {paths}
                onchange={(name, none) => {
                  // The start was chosen for the other track (#314)
                  if (name !== clip.music) clip.music_offset = null;
                  clip.music = name;
                  clip.no_music = none;
                  touch(i);
                }}
              />

              <SfxList effects={clip.sfx} names={sfx} {paths} onchange={() => setEffects(i)} />
            </div>

            {#if clip.cut_seconds != null}
              <p class="text-fg-muted text-xs">
                {t('review.cut_length', {
                  cut: Math.round(clip.cut_seconds),
                  raw: Math.round(clip.end - clip.start),
                })}
              </p>
            {/if}
          </div>
        </details>
      {/if}
    </section>
  {/each}
</div>
