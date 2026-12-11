<script lang="ts">
  import { convertFileSrc } from '@tauri-apps/api/core';
  import { onMount } from 'svelte';
  import { SvelteMap, SvelteSet } from 'svelte/reactivity';

  import {
    assetsApi,
    errorText,
    reviewApi,
    vodsApi,
    type AssetsView,
    type ReviewClip,
    type Vod,
  } from '../api';
  import { t } from '../i18n/index.svelte';
  import { queue } from './queue.svelte';
  import { formatTime, parseTime, retext, wordsText } from './review';

  let { vod, onclose }: { vod: Vod; onclose: (notice?: string) => void } = $props();

  let clips = $state<ReviewClip[]>([]);
  /** Drafts of the time fields and subtitle texts, so typing is not reformatted. */
  let times = $state<{ start: string; end: string }[]>([]);
  let texts = $state<string[]>([]);
  /** Clips (0-based) changed since they were loaded or saved. */
  const changed = new SvelteSet<number>();
  let music = $state<string[]>([]);
  let sfx = $state<string[]>([]);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state('');
  let saved = $state(false);
  type PreviewState =
    { state: 'loading' } | { state: 'error'; message: string } | { state: 'ready'; src: string };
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

  function names(view: AssetsView, kind: 'music' | 'sfx'): string[] {
    return view.files.filter((f) => f.kind === kind && !f.problem).map((f) => f.name);
  }

  function show(next: ReviewClip[]) {
    clips = next;
    times = next.map((c) => ({ start: formatTime(c.start), end: formatTime(c.end) }));
    texts = next.map((c) => wordsText(c.words));
    changed.clear();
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
      if (assets) {
        music = names(assets, 'music');
        sfx = names(assets, 'sfx');
      }
    } catch (e) {
      error = errorText(e);
    } finally {
      loading = false;
    }
  }

  function touch(i: number) {
    changed.add(i);
    saved = false;
  }

  async function showPreview(i: number) {
    const clip = clips[i];
    if (!clip) return;
    previews.set(i, { state: 'loading' });
    try {
      const p = await reviewApi.preview(vod.id, i + 1, clip.start, clip.end);
      // A media fragment starts at the clip and stops at its end
      previews.set(i, { state: 'ready', src: `${convertFileSrc(p.file)}#t=${p.start},${p.end}` });
    } catch (e) {
      previews.set(i, { state: 'error', message: errorText(e) });
    }
  }

  function setTime(i: number, key: 'start' | 'end', value: string) {
    const clip = clips[i];
    const draft = times[i];
    if (!clip || !draft) return;
    previews.delete(i); // shows the old range
    draft[key] = value;
    const seconds = parseTime(value);
    if (seconds != null) {
      clip[key] = seconds;
      clip.cut_seconds = null; // planned for the old range; the render plans the cuts again
    }
    touch(i);
  }

  function setText(i: number, value: string) {
    const clip = clips[i];
    if (!clip) return;
    texts[i] = value;
    clip.words = retext(clip.words, value, clip.start, clip.end);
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
    touch(i);
  }

  async function save(): Promise<boolean> {
    busy = true;
    error = '';
    try {
      await reviewApi.save(vod.id, $state.snapshot(clips));
      show(await reviewApi.load(vod.id));
      saved = true;
      return true;
    } catch (e) {
      error = errorText(e);
      return false;
    } finally {
      busy = false;
    }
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

  onMount(load);
</script>

<div class="flex flex-col gap-4">
  <div class="flex flex-wrap items-center gap-3">
    <button type="button" class="btn-secondary" onclick={() => onclose()}>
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
      onclick={save}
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
        disabled={busy || loading || anyInvalid || active || changed.size === 0}
        onclick={() => render([...changed].sort((a, b) => a - b))}
      >
        {t('review.render_changed', { n: changed.size })}
      </button>
    {/if}
  </div>

  {#if error}
    <p role="alert" class="text-danger text-sm break-words">{error}</p>
  {:else if saved}
    <p role="status" class="text-fg-muted text-sm">{t('review.saved')}</p>
  {/if}

  {#if loading}
    <p class="text-fg-muted text-sm">{t('review.loading')}</p>
  {:else if clips.length === 0 && !error}
    <p class="text-fg-muted text-sm">{t('review.none')}</p>
  {/if}

  {#each clips as clip, i (i)}
    {@const preview = previews.get(i)}
    <section
      class="bg-surface-2 flex flex-col gap-3 rounded-lg p-4"
      class:opacity-60={clip.discarded}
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
        {#if changed.has(i)}
          <span class="text-warning text-xs">{t('review.changed')}</span>
        {/if}
        {#if !clip.discarded}
          <button
            type="button"
            class="btn-secondary"
            disabled={invalid[i] || previews.get(i)?.state === 'loading'}
            onclick={() => showPreview(i)}
          >
            {t('review.preview')}
          </button>
        {/if}
        {#if inReview}
          <button
            type="button"
            class="btn-secondary"
            aria-pressed={!!clip.discarded}
            disabled={busy}
            onclick={() => toggleDiscard(i)}
          >
            {clip.discarded ? t('review.restore') : t('review.discard')}
          </button>
        {/if}
        {#if !inReview}
          <button
            type="button"
            class="btn-secondary"
            disabled={busy || active || invalid[i]}
            onclick={() => render([i])}
          >
            {t('review.render_one')}
          </button>
        {/if}
      </div>

      {#if clip.discarded}
        <p class="text-fg-muted text-xs">{t('review.discarded')}</p>
      {:else}
        {#if preview?.state === 'loading'}
          <p role="status" class="text-fg-muted text-xs">{t('review.preview_loading')}</p>
        {:else if preview?.state === 'error'}
          <p role="alert" class="text-danger text-xs break-words">{preview.message}</p>
        {:else if preview?.state === 'ready'}
          <!-- svelte-ignore a11y_media_has_caption -->
          <video
            class="max-h-72 w-full rounded-md bg-black"
            controls
            autoplay
            src={preview.src}
            aria-label={t('review.preview_player', { n: i + 1 })}
          ></video>
        {/if}

        <div class="grid grid-cols-[8rem_8rem_1fr] gap-3">
          <label class="flex flex-col gap-1 text-xs">
            <span class="text-fg-muted">{t('review.field.start')}</span>
            <input
              class="input font-mono"
              class:border-danger={parseTime(times[i]?.start ?? '') == null}
              value={times[i]?.start}
              oninput={(e) => setTime(i, 'start', e.currentTarget.value)}
            />
          </label>
          <label class="flex flex-col gap-1 text-xs">
            <span class="text-fg-muted">{t('review.field.end')}</span>
            <input
              class="input font-mono"
              class:border-danger={invalid[i]}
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
          <p class="text-danger text-xs">{t('review.invalid')}</p>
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
          <label class="flex flex-col gap-1 text-xs">
            <span class="text-fg-muted">{t('review.field.music')}</span>
            <select
              class="input w-64"
              value={clip.music}
              onchange={(e) => {
                clip.music = e.currentTarget.value;
                touch(i);
              }}
            >
              <option value="">{t('review.no_music')}</option>
              {#each clip.music && !music.includes(clip.music) ? [clip.music, ...music] : music as name (name)}
                <option value={name}>{name}</option>
              {/each}
            </select>
          </label>

          <fieldset class="flex flex-col gap-1 text-xs">
            <legend class="text-fg-muted mb-1">{t('review.field.sfx')}</legend>
            {#each clip.sfx as effect, j (j)}
              <div class="flex items-center gap-2">
                <select
                  class="input w-48"
                  aria-label={t('review.sfx_file')}
                  value={effect.file}
                  onchange={(e) => {
                    effect.file = e.currentTarget.value;
                    touch(i);
                  }}
                >
                  {#each sfx.includes(effect.file) ? sfx : [effect.file, ...sfx] as name (name)}
                    <option value={name}>{name}</option>
                  {/each}
                </select>
                <input
                  class="input w-20 font-mono"
                  type="number"
                  min="0"
                  step="0.1"
                  aria-label={t('review.sfx_at')}
                  value={effect.at}
                  oninput={(e) => {
                    effect.at = Number(e.currentTarget.value) || 0;
                    touch(i);
                  }}
                />
                <span class="text-fg-muted">s</span>
                <button
                  type="button"
                  class="btn-secondary"
                  aria-label={t('review.sfx_remove')}
                  onclick={() => {
                    clip.sfx.splice(j, 1);
                    touch(i);
                  }}
                >
                  ×
                </button>
              </div>
            {/each}
            {#if sfx.length}
              <button
                type="button"
                class="text-accent-text self-start underline"
                onclick={() => {
                  clip.sfx.push({ file: sfx[0] ?? '', at: 0 });
                  touch(i);
                }}
              >
                {t('review.sfx_add')}
              </button>
            {/if}
          </fieldset>
        </div>

        {#if clip.cut_seconds != null}
          <p class="text-fg-muted text-xs">
            {t('review.cut_length', {
              cut: Math.round(clip.cut_seconds),
              raw: Math.round(clip.end - clip.start),
            })}
          </p>
        {/if}
        {#if clip.reason}
          <p class="text-fg-muted text-xs">{t('review.reason', { reason: clip.reason })}</p>
        {/if}
      {/if}
    </section>
  {/each}
</div>
