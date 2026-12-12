<script lang="ts">
  import { convertFileSrc } from '@tauri-apps/api/core';
  import { Clapperboard, ListChecks } from '@lucide/svelte';
  import { onMount } from 'svelte';

  import {
    clipsApi,
    errorText,
    onCoreEvents,
    vodsApi,
    type ClipItem,
    type Editor,
    type Vod,
  } from '../api';
  import EmptyState from '../components/EmptyState.svelte';
  import { i18n, t } from '../i18n/index.svelte';
  import { nav } from '../nav.svelte';
  import { queue } from '../vods/queue.svelte';
  import TrimPanel from './TrimPanel.svelte';

  let clips = $state<ClipItem[] | null>(null);
  let thumbs = $state<Record<string, string>>({});
  /** The clip version each thumbnail was made from. */
  const shown: Record<string, string> = {};
  let selected = $state<ClipItem | null>(null);
  let withMusic = $state(true);
  let error = $state('');
  let notice = $state('');
  /** VODs whose selection waits for the review: their clips are rendered only after it (#168). */
  let waiting = $state<Vod[]>([]);
  /** Installed video editors (#129); the others get no button. */
  let editors = $state<Editor[]>([]);

  async function loadWaiting() {
    try {
      waiting = (await vodsApi.list()).vods.filter((v) => v.status === 'review');
    } catch {
      waiting = []; // no channel yet: nothing can wait
    }
  }

  /** One VOD: open its review. Several: the review tab lists them (#169). */
  function review() {
    const only = waiting.length === 1 ? waiting[0] : undefined;
    if (only) nav.openReview(only.id);
    else nav.go('review');
  }

  const waitingText = $derived(
    waiting.length === 1
      ? t('clips.waiting.one', { title: waiting[0]?.title ?? '' })
      : t('clips.waiting.many', { n: waiting.length }),
  );
  const reviewLabel = $derived(t('clips.waiting.open'));

  const key = (c: ClipItem) => `${c.vod_id}/${c.index}`;
  /** Changes when the clip is rendered again (#150): the files keep their paths. */
  const version = (c: ClipItem) => `${key(c)}@${c.created_at}`;
  /** The file a card shows: the music version if there is one, else the clean one. */
  const preferred = (c: ClipItem) =>
    c.music_exists ? c.music_file : c.clean_exists ? c.clean_file : null;

  async function load() {
    try {
      clips = await clipsApi.list();
      error = '';
      // A clip rendered again: show its new times and files, and drop its old thumbnail.
      const open = selected;
      if (open) selected = clips.find((c) => key(c) === key(open)) ?? null;
      thumbs = Object.fromEntries(
        Object.entries(thumbs).filter(([k]) =>
          clips?.some((c) => key(c) === k && shown[k] === version(c)),
        ),
      );
    } catch (e) {
      error = errorText(e);
      clips = [];
    }
    // Thumbnails one after another: each runs ffmpeg once, then comes from the cache.
    for (const clip of clips) {
      const file = preferred(clip);
      if (!file || thumbs[key(clip)]) continue;
      try {
        thumbs[key(clip)] = await clipsApi.thumbnail(file);
        shown[key(clip)] = version(clip);
      } catch {
        // no thumbnail; the card shows a placeholder
      }
    }
  }

  function open(clip: ClipItem) {
    selected = clip;
    withMusic = clip.music_exists;
    notice = '';
  }

  const playing = $derived(
    selected
      ? withMusic && selected.music_exists
        ? selected.music_file
        : selected.clean_exists
          ? selected.clean_file
          : null
      : null,
  );

  async function copyCaption(clip: ClipItem) {
    try {
      await navigator.clipboard.writeText(clip.caption);
      notice = t('clips.copied');
    } catch (e) {
      error = errorText(e);
    }
  }

  async function reveal(path: string | null) {
    if (!path) return;
    try {
      await clipsApi.reveal(path);
    } catch (e) {
      error = errorText(e);
    }
  }

  async function openIn(editor: Editor, clip: ClipItem) {
    if (!clip.resolve_dir) return;
    error = '';
    notice = '';
    try {
      await clipsApi.openIn(editor, clip.resolve_dir, clip.vod_id);
      notice = t(`clips.opened.${editor}`);
    } catch (e) {
      error = errorText(e);
    }
  }

  const seconds = (c: ClipItem) => Math.round(c.end - c.start);
  const clock = (s: number) =>
    `${Math.floor(s / 3600)}:${String(Math.floor((s % 3600) / 60)).padStart(2, '0')}:${String(Math.floor(s % 60)).padStart(2, '0')}`;
  const dateFormat = $derived(new Intl.DateTimeFormat(i18n.locale, { dateStyle: 'medium' }));

  onMount(() => {
    void load();
    void loadWaiting();
    clipsApi.editors().then(
      (found) => (editors = found),
      () => {}, // no buttons then
    );
    // A VOD reaches or leaves the review: show or hide the hint.
    const offChanges = queue.onChanges((changes) => {
      if (changes.some((c) => c.status === 'review' || waiting.some((v) => v.id === c.vod_id)))
        void loadWaiting();
    });
    // A finished clip (e.g. one rendered again from the trim panel) shows up without leaving the view.
    const off = onCoreEvents((batch) => {
      if (batch.some((e) => e.type === 'clip_done')) void load();
    });
    return () => {
      offChanges();
      void off.then((f) => f());
    };
  });
</script>

{#if error}
  <p role="alert" class="text-danger mb-4 text-sm break-words">{error}</p>
{/if}

{#if clips && clips.length === 0 && waiting.length}
  <EmptyState
    icon={ListChecks}
    title={waitingText}
    body={t('clips.waiting.body')}
    action={{ label: reviewLabel, run: review }}
  />
{:else if clips && clips.length === 0}
  <EmptyState
    icon={Clapperboard}
    title={t('view.clips.empty')}
    body={t('view.clips.body')}
    action={{ label: t('view.clips.action'), run: () => nav.go('vods') }}
  />
{:else if clips}
  {#if waiting.length}
    <div
      role="status"
      class="border-line bg-surface mb-4 flex items-center gap-3 rounded-lg border px-4 py-3"
    >
      <ListChecks size={18} class="text-accent-text shrink-0" aria-hidden="true" />
      <div class="min-w-0 flex-1">
        <p class="text-fg text-sm font-medium">{waitingText}</p>
        <p class="text-fg-muted text-xs">{t('clips.waiting.body')}</p>
      </div>
      <button type="button" class="btn-secondary shrink-0" onclick={review}>{reviewLabel}</button>
    </div>
  {/if}
  <div class="flex gap-6">
    <ul class="grid flex-1 auto-rows-min grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-4">
      {#each clips as clip (key(clip))}
        <li>
          <button
            type="button"
            class="group bg-surface-2 w-full overflow-hidden rounded-lg text-left outline-offset-2 {selected &&
            key(selected) === key(clip)
              ? 'ring-accent ring-2'
              : ''}"
            aria-pressed={selected ? key(selected) === key(clip) : false}
            onclick={() => open(clip)}
          >
            <div class="bg-surface relative aspect-[9/16]">
              {#if thumbs[key(clip)]}
                <img src={thumbs[key(clip)]} alt="" class="h-full w-full object-cover" />
              {/if}
              <span
                class="absolute right-1.5 bottom-1.5 rounded bg-black/70 px-1.5 py-0.5 text-xs text-white tabular-nums"
              >
                {seconds(clip)} s
              </span>
              {#if !preferred(clip)}
                <span
                  class="text-danger absolute inset-x-0 top-1/2 -translate-y-1/2 text-center text-xs"
                >
                  {t('clips.missing')}
                </span>
              {/if}
            </div>
            <div class="px-2.5 py-2">
              <p class="text-fg line-clamp-2 text-sm font-medium">{clip.title}</p>
              <p class="text-fg-muted mt-0.5 text-xs">
                {dateFormat.format(clip.created_at)} ·
                {#if clip.source === 'twitch_clip'}
                  <span class="bg-surface text-accent-text rounded px-1 py-0.5 whitespace-nowrap">
                    {t('clips.source.twitch_clip')}
                  </span>
                {:else}
                  {t('clips.number', { n: clip.index })}
                {/if}
              </p>
            </div>
          </button>
        </li>
      {/each}
    </ul>

    {#if selected}
      {@const clip = selected}
      <section
        aria-labelledby="clip-title"
        class="bg-surface-2 sticky top-0 flex w-80 shrink-0 flex-col gap-3 self-start rounded-lg p-4"
      >
        <h2 id="clip-title" class="text-fg text-base font-medium">{selected.title}</h2>
        {#if playing}
          {#key `${playing}@${selected.created_at}`}
            <!-- svelte-ignore a11y_media_has_caption (burned-in subtitles are part of the video) -->
            <video
              src={convertFileSrc(playing)}
              controls
              class="aspect-[9/16] w-full rounded bg-black"
            ></video>
          {/key}
        {:else}
          <p class="text-danger text-sm">{t('clips.missing_detail')}</p>
        {/if}
        {#if selected.music_exists && selected.clean_exists}
          <div role="group" aria-label={t('clips.version')} class="flex gap-1 text-sm">
            <button
              type="button"
              class={withMusic ? 'btn-primary' : 'btn-secondary'}
              aria-pressed={withMusic}
              onclick={() => (withMusic = true)}
            >
              {t('clips.with_music')}
            </button>
            <button
              type="button"
              class={withMusic ? 'btn-secondary' : 'btn-primary'}
              aria-pressed={!withMusic}
              onclick={() => (withMusic = false)}
            >
              {t('clips.without_music')}
            </button>
          </div>
        {/if}
        <dl class="text-sm">
          <dt class="text-fg-muted text-xs">{t('clips.hook')}</dt>
          <dd class="text-fg mb-2">{selected.hook || '—'}</dd>
          <dt class="text-fg-muted text-xs">{t('clips.caption')}</dt>
          <dd class="text-fg mb-2 whitespace-pre-wrap">{selected.caption || '—'}</dd>
          {#if selected.source === 'twitch_clip'}
            <dt class="text-fg-muted text-xs">{t('clips.length')}</dt>
            <dd class="text-fg tabular-nums">{seconds(selected)} s</dd>
          {:else}
            <dt class="text-fg-muted text-xs">{t('clips.in_vod')}</dt>
            <dd class="text-fg tabular-nums">
              {clock(selected.start)} – {clock(selected.end)}
            </dd>
          {/if}
        </dl>
        <div class="flex flex-wrap gap-2">
          <button type="button" class="btn-secondary" onclick={() => copyCaption(clip)}>
            {t('clips.copy_caption')}
          </button>
          {#if playing}
            <button type="button" class="btn-secondary" onclick={() => reveal(playing)}>
              {t('clips.reveal')}
            </button>
          {/if}
          {#if selected.resolve_dir}
            <button type="button" class="btn-secondary" onclick={() => reveal(clip.resolve_dir)}>
              {t('clips.resolve')}
            </button>
            {#each editors as editor (editor)}
              {#if editor !== 'premiere' || clip.premiere}
                <button type="button" class="btn-secondary" onclick={() => openIn(editor, clip)}>
                  {t(`clips.open.${editor}`)}
                </button>
              {/if}
            {/each}
          {/if}
        </div>
        {#if notice}
          <p role="status" class="text-fg-muted text-xs">{notice}</p>
        {/if}
        {#if clip.source === 'vod'}
          {#key version(clip)}
            <TrimPanel {clip} />
          {/key}
        {/if}
      </section>
    {/if}
  </div>
{/if}
