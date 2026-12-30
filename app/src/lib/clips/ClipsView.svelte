<script lang="ts">
  import {
    Captions,
    Check,
    Circle,
    Clapperboard,
    Eye,
    Heart,
    ListChecks,
    Pencil,
    Sparkles,
  } from '@lucide/svelte';
  import { onMount, tick } from 'svelte';

  import {
    clipsApi,
    errorText,
    onCoreEvents,
    tiktokApi,
    vodsApi,
    type ClipItem,
    type Editor,
    type FileStats,
    type OwnVideo,
    type Vod,
  } from '../api';
  import EmptyState from '../components/EmptyState.svelte';
  import SwapText from '../components/SwapText.svelte';
  import Skeleton from '../components/Skeleton.svelte';
  import { i18n, t } from '../i18n/index.svelte';
  import { single } from '../pointer';
  import { nav } from '../nav.svelte';
  import { toast, toasts } from '../toast.svelte';
  import { failureText } from '../vods/failure';
  import { queue } from '../vods/queue.svelte';
  import ClipEditor from './ClipEditor.svelte';
  import CombineClips from './CombineClips.svelte';
  import CutPromptDialog from './CutPromptDialog.svelte';
  import DropTargets from './DropTargets.svelte';
  import OwnVideoJobs from './OwnVideoJobs.svelte';
  import { select } from './selection';
  import { tooltip } from '../components/tooltip';
  import { pop } from '../motion';

  let clips = $state<ClipItem[] | null>(null);
  let thumbs = $state<Record<string, string>>({});
  /** The clip version each thumbnail was made from. */
  const shown: Record<string, string> = {};
  /** Keys of the marked clips (#329); the anchor is where a Shift-click range starts. */
  let marked = $state<Set<string>>(new Set());
  let anchor: string | null = null;
  /** A batch action running: its buttons are off until it is done. */
  let busy = $state(false);
  /** The first click on Delete only asks; the second deletes (#329). */
  let askingDelete = $state(false);
  /** The clip open in the editor (#226). */
  let editing = $state<ClipItem | null>(null);
  let error = $state('');
  let notice = $state('');
  let list = $state<HTMLUListElement>();
  /** VODs whose selection waits for the review: their clips are rendered only after it (#168). */
  let waiting = $state<Vod[]>([]);
  /** Installed video editors (#129); the others get no button. */
  let editors = $state<Editor[]>([]);
  /** TikTok numbers per clip file (#325); empty without a login that may read them. */
  let stats = $state<Record<string, FileStats>>({});
  let reconnect = $state(false);
  let sort = $state<'date' | 'views'>('date');

  async function loadStats() {
    try {
      // The stored numbers at once, then what TikTok says now
      for (const refresh of [false, true]) {
        const now = await tiktokApi.stats(refresh);
        stats = Object.fromEntries(now.stats.map((s) => [s.file, s]));
        reconnect = now.reconnect;
      }
      // TikTok may just have reported new posts (#477)
      const now = await clipsApi.list();
      const posted = new Set(now.filter((c) => c.posted).map(key));
      if (clips?.some((c) => c.posted !== posted.has(key(c))))
        clips = clips.map((c) => ({ ...c, posted: posted.has(key(c)) }));
    } catch {
      // Only extra: the gallery works without it
    }
  }

  /** The numbers of a clip: all its versions together. */
  function clipStats(c: ClipItem) {
    const found = [c.music_file, c.clean_file, c.ai_file].flatMap((f) =>
      f && stats[f] ? [stats[f]] : [],
    );
    if (!found.length) return null;
    const sum = (k: 'views' | 'likes' | 'comments' | 'shares') =>
      found.reduce((n, s) => n + s[k], 0);
    return {
      views: sum('views'),
      likes: sum('likes'),
      comments: sum('comments'),
      shares: sum('shares'),
    };
  }

  const hasStats = $derived((clips ?? []).some((c) => clipStats(c)));

  // Search and filters (#477)
  let search = $state('');
  /** Empty, `source:<source>` or `vod:<id>`. */
  let from = $state('');
  let status = $state<'' | 'posted' | 'open'>('');
  const SOURCES = ['vod', 'twitch_clip', 'own_video'] as const;
  const sources = $derived(SOURCES.filter((s) => clips?.some((c) => c.source === s)));
  /** The VODs that have clips, in the gallery's order. */
  const vods = $derived(
    Object.entries(
      Object.fromEntries(
        (clips ?? [])
          .filter((c) => c.source === 'vod')
          .map((c) => [`vod:${c.vod_id}`, c.vod_title || c.vod_id]),
      ),
    ),
  );
  const filtered = $derived.by(() => {
    const words = search.toLocaleLowerCase().split(/\s+/).filter(Boolean);
    return (clips ?? []).filter((c) => {
      const text = `${c.title}\n${c.hook}\n${c.caption}`.toLocaleLowerCase();
      return (
        words.every((w) => text.includes(w)) &&
        (!from || from === `source:${c.source}` || from === `vod:${c.vod_id}`) &&
        (!status || c.posted === (status === 'posted'))
      );
    });
  });
  function resetFilters() {
    search = '';
    from = '';
    status = '';
  }

  /** The clips in the order on screen; clips without numbers come last. */
  const sorted = $derived.by(() => {
    if (sort === 'date' || !hasStats) return filtered;
    const views = (c: ClipItem) => clipStats(c)?.views ?? -1;
    return [...filtered].sort((a, b) => views(b) - views(a));
  });
  const short = $derived(new Intl.NumberFormat(i18n.locale, { notation: 'compact' }));
  const full = $derived(new Intl.NumberFormat(i18n.locale));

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
      const open = editing;
      if (open) editing = clips.find((c) => key(c) === key(open)) ?? null;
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
        thumbs[key(clip)] = ''; // no thumbnail: the card stays empty
      }
    }
  }

  function edit(clip: ClipItem) {
    marked = new Set([key(clip)]);
    anchor = key(clip);
    editing = clip;
  }

  function mark(clip: ClipItem, e: MouseEvent) {
    askingDelete = false;
    ({ marked, anchor } = select(sorted.map(key), marked, anchor, key(clip), {
      toggle: e.ctrlKey || e.metaKey,
      range: e.shiftKey,
    }));
  }

  /** Only what is on screen: a filter must not let a batch action reach hidden clips. */
  const markedClips = $derived(filtered.filter((c) => marked.has(key(c))));
  const allPosted = $derived(markedClips.every((c) => c.posted));
  /** Only clips of the same VOD can be combined (#555). */
  const oneVod = $derived(
    markedClips.every((c) => c.source === 'vod' && c.vod_id === markedClips[0]?.vod_id),
  );

  async function setPosted(list: ClipItem[], posted: boolean) {
    const refs = list.map((c) => ({ vod_id: c.vod_id, index: c.index }));
    await clipsApi.setPosted(refs, posted);
    const keys = new Set(list.map(key));
    clips = (clips ?? []).map((c) => (keys.has(key(c)) ? { ...c, posted } : c));
    return '';
  }

  async function togglePosted(clip: ClipItem) {
    error = '';
    try {
      await setPosted([clip], !clip.posted);
    } catch (e) {
      error = errorText(e);
    }
  }

  /** Run a batch action on the marked clips. Errors, and what was left out, show above the gallery. */
  async function batch(run: (list: ClipItem[]) => Promise<string>) {
    if (run !== remove) askingDelete = false;
    busy = true;
    error = '';
    notice = '';
    try {
      notice = await run(markedClips);
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  /** Render the marked clips again, one job per VOD. */
  async function renderAgain(list: ClipItem[]) {
    const byVod: Record<string, number[]> = {};
    for (const c of list) {
      (byVod[c.vod_id] ??= []).push(c.index);
      // Own videos are in no list that names them
      if (c.source === 'own_video') queue.titles[c.vod_id] ??= c.title;
    }
    for (const [vod, indices] of Object.entries(byVod))
      queue.jobs = await vodsApi.renderClips(vod, indices);
    toast(t('clips.batch.queued', { n: list.length }));
    return '';
  }

  /** TikTok takes at most 5 drafts in 24 hours that are not posted yet. */
  const TIKTOK_OPEN_DRAFTS = 5;

  /** Send the marked clips to the TikTok inbox one after another; clips without a file are
   * skipped, and never more than TikTok's limit at once. A refusal stops the rest. */
  async function sendDrafts(list: ClipItem[]) {
    const all = list.map(preferred).filter((f): f is string => f !== null);
    const files = all.slice(0, TIKTOK_OPEN_DRAFTS);
    for (const [i, file] of files.entries()) {
      notice = t('clips.batch.sending', { i: i + 1, n: files.length });
      try {
        await tiktokApi.uploadDraft(file);
      } catch (e) {
        notice = '';
        throw new Error(
          `${t('clips.batch.send_stopped', { i, n: files.length })} ${errorText(e)}`,
          {
            cause: e,
          },
        );
      }
    }
    const sent = t('clips.batch.sent', { n: files.length });
    if (all.length > files.length)
      return `${sent} ${t('clips.batch.send_limit', { max: TIKTOK_OPEN_DRAFTS, left: all.length - files.length })}`;
    toast(sent);
    return '';
  }

  /** Delete the marked clips for good, after a second click. */
  async function remove(list: ClipItem[]) {
    if (!askingDelete) {
      askingDelete = true;
      return '';
    }
    askingDelete = false;
    const deleted = await clipsApi.delete(list.map((c) => ({ vod_id: c.vod_id, index: c.index })));
    marked = new Set();
    await load();
    if (deleted < list.length)
      return t('clips.batch.deleted_some', { n: deleted, kept: list.length - deleted });
    toast(t('clips.batch.deleted', { n: deleted }));
    return '';
  }

  /** Show one file per VOD in the file manager. */
  async function reveal(list: ClipItem[]) {
    const files: Record<string, string> = {};
    for (const c of list) {
      const file = preferred(c);
      if (file) files[c.vod_id] ??= file;
    }
    for (const file of Object.values(files)) await clipsApi.reveal(file);
    return '';
  }

  function oncaption(caption: string) {
    const open = editing;
    if (!open) return;
    editing = { ...open, caption };
    clips = (clips ?? []).map((c) => (key(c) === key(open) ? { ...c, caption } : c));
  }

  /** Not every webview focuses a clicked button, so the dialog cannot do this on its own. */
  async function closed() {
    editing = null;
    await tick();
    list?.querySelector<HTMLElement>('[data-clip][aria-pressed="true"]')?.focus();
  }

  /** Own videos for which the AI's prompt is being written (#513). */
  let prompting = $state<string[] | null>(null);

  /** The user's own videos: subtitles (#230) or one clip each by the AI (#473), queued as jobs. */
  async function addOwn(cut: boolean, dropped?: string[]) {
    error = '';
    notice = '';
    try {
      const files = dropped ?? (await clipsApi.pickOwnVideos());
      if (!files.length) return;
      const { videos, rejected } = await clipsApi.checkOwnVideos(files);
      if (rejected.length) error = t('clips.drop.rejected', { files: rejected.join(', ') });
      if (!videos.length) return;
      if (cut) prompting = videos;
      else await queueOwn(videos.map((file) => ({ file, prompt: '' })));
    } catch (e) {
      error = errorText(e);
    }
  }

  async function queueOwn(videos: OwnVideo[], cut = false, prompt = '') {
    const { snapshot, added } = await clipsApi.addOwnVideos(videos, cut, prompt);
    queue.jobs = snapshot;
    for (const job of added) {
      const file = job.source_file ?? '';
      queue.titles[job.vod_id] = file.split(/[\\/]/).pop() || job.vod_id;
    }
  }

  const seconds = (c: ClipItem) => Math.round(c.end - c.start);
  const dateFormat = $derived(new Intl.DateTimeFormat(i18n.locale, { dateStyle: 'medium' }));

  onMount(() => {
    void load();
    void loadWaiting();
    void loadStats();
    clipsApi.editors().then(
      (found) => (editors = found),
      () => {}, // no buttons then
    );
    // A VOD reaches or leaves the review: show or hide the hint.
    const offChanges = queue.onChanges((changes) => {
      if (changes.some((c) => c.status === 'review' || waiting.some((v) => v.id === c.vod_id)))
        void loadWaiting();
      // An own video has no list that shows why it failed; clips rendered again are queued here
      const failed = changes.find((c) => (c.vod_id.startsWith('file:') || c.partial) && c.error);
      if (failed?.error) {
        const reason = failureText(failed.error);
        toasts.clear();
        notice = '';
        error = failed.partial
          ? t('clips.render_failed', { error: reason })
          : t('clips.own_video.failed', {
              name: queue.titles[failed.vod_id] ?? '',
              error: reason,
            });
      }
    });
    // A finished clip (e.g. one rendered again from the editor) shows up without leaving the view.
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

<div class="mb-4 flex flex-wrap items-center gap-3">
  <p class="text-fg-muted min-w-60 flex-1 text-sm">
    {#if notice}
      <span role="status">{notice}</span>
    {:else if clips?.length}
      {t('clips.edit.hint')}
    {/if}
  </p>
  {#if hasStats && clips?.length}
    <label class="text-fg-muted flex items-center gap-2 text-sm">
      {t('clips.sort')}
      <select class="input" bind:value={sort}>
        <option value="date">{t('clips.sort.date')}</option>
        <option value="views">{t('clips.sort.views')}</option>
      </select>
    </label>
  {/if}
  <button
    type="button"
    class="btn-secondary inline-flex items-center gap-1.5"
    onclick={() => addOwn(false)}
  >
    <Captions size={16} aria-hidden="true" />
    {t('clips.own_video.add')}
  </button>
  <button
    type="button"
    class="btn-secondary inline-flex items-center gap-1.5"
    aria-describedby="own-cut-hint"
    onclick={() => addOwn(true)}
  >
    <Sparkles size={16} aria-hidden="true" />
    {t('clips.own_cut.add')}
  </button>
  <p id="own-cut-hint" class="text-fg-muted w-full text-right text-xs">
    {t('clips.own_cut.hint')}
  </p>
</div>

<DropTargets
  off={editing !== null || prompting !== null}
  ondrop={(files, cut) => addOwn(cut, files)}
/>
{#if prompting}
  <CutPromptDialog
    files={prompting}
    onstart={(videos, prompt) => queueOwn(videos, true, prompt)}
    onclose={() => (prompting = null)}
  />
{/if}
<OwnVideoJobs onerror={(m) => (error = m)} />

{#if reconnect && clips?.length}
  <p class="text-fg-muted mb-4 text-xs">
    {t('clips.stats.reconnect')}
    <button type="button" class="text-accent-text underline" onclick={() => nav.go('settings')}>
      {t('clips.stats.settings')}
    </button>
  </p>
{/if}

{#if !clips}
  <Skeleton shape="cards" />
{:else if clips.length === 0 && waiting.length}
  <EmptyState
    icon={ListChecks}
    title={waitingText}
    body={t('clips.waiting.body')}
    action={{ label: reviewLabel, run: review }}
  />
{:else if clips.length === 0}
  <EmptyState
    icon={Clapperboard}
    title={t('view.clips.empty')}
    body={t('view.clips.body')}
    action={{ label: t('view.clips.action'), run: () => nav.go('vods') }}
  />
{:else}
  {#if waiting.length}
    <div
      role="status"
      class="border-line bg-surface-2 mb-4 flex items-center gap-3 rounded-lg border px-4 py-3"
    >
      <ListChecks size={18} class="text-accent-text shrink-0" aria-hidden="true" />
      <div class="min-w-0 flex-1">
        <p class="text-fg text-sm font-medium">{waitingText}</p>
        <p class="text-fg-muted text-xs">{t('clips.waiting.body')}</p>
      </div>
      <button type="button" class="btn-secondary shrink-0" onclick={review}>{reviewLabel}</button>
    </div>
  {/if}
  <div role="search" class="mb-4 flex flex-wrap items-center gap-3">
    <input
      type="search"
      class="input min-w-48 flex-1"
      aria-label={t('clips.search')}
      placeholder={t('clips.search.hint')}
      bind:value={search}
    />
    {#if sources.length > 1 || vods.length > 1}
      <label class="text-fg-muted flex items-center gap-2 text-sm">
        {t('clips.filter.from')}
        <select class="input max-w-56" bind:value={from}>
          <option value="">{t('clips.filter.all')}</option>
          {#if sources.length > 1}
            {#each sources as source (source)}
              <option value={`source:${source}`}>{t(`clips.filter.source.${source}`)}</option>
            {/each}
          {/if}
          {#if vods.length}
            <optgroup label={t('clips.filter.vods')}>
              {#each vods as [id, title] (id)}
                <option value={id}>{title}</option>
              {/each}
            </optgroup>
          {/if}
        </select>
      </label>
    {/if}
    <label class="text-fg-muted flex items-center gap-2 text-sm">
      {t('clips.filter.status')}
      <select class="input" bind:value={status}>
        <option value="">{t('clips.filter.all')}</option>
        <option value="open">{t('clips.not_posted')}</option>
        <option value="posted">{t('clips.posted')}</option>
      </select>
    </label>
  </div>
  {#if !filtered.length}
    <p role="status" class="text-fg-muted text-sm">
      {t('clips.filter.none')}
      <button type="button" class="text-accent-text underline" onclick={resetFilters}>
        {t('clips.filter.reset')}
      </button>
    </p>
  {/if}
  {#if markedClips.length > 1}
    <div
      role="toolbar"
      aria-label={t('clips.batch.label')}
      class="bg-surface-2 mb-4 flex flex-wrap items-center gap-2 rounded-lg px-3 py-2"
    >
      <span class="text-fg flex-1 text-sm">
        <SwapText digits text={t('clips.batch.marked', { n: markedClips.length })} />
      </span>
      <button
        type="button"
        class="btn-secondary"
        disabled={busy}
        onclick={() => batch(renderAgain)}
      >
        {t('clips.batch.render')}
      </button>
      {#if oneVod}
        {#key markedClips.map(key).join()}
          <CombineClips list={markedClips} disabled={busy} ondone={() => (marked = new Set())} />
        {/key}
      {/if}
      <button type="button" class="btn-secondary" disabled={busy} onclick={() => batch(sendDrafts)}>
        {t('clips.batch.tiktok')}
      </button>
      <button
        type="button"
        class="btn-secondary"
        disabled={busy}
        onclick={() => batch((list) => setPosted(list, !allPosted))}
      >
        {allPosted ? t('clips.batch.not_posted') : t('clips.batch.posted')}
      </button>
      <button type="button" class="btn-secondary" disabled={busy} onclick={() => batch(reveal)}>
        {t('clips.batch.reveal')}
      </button>
      <button
        type="button"
        class={askingDelete ? 'btn-danger' : 'btn-secondary'}
        disabled={busy}
        onclick={(e) => single(e) && batch(remove)}
      >
        <SwapText
          text={askingDelete
            ? t('clips.batch.delete_confirm', { n: markedClips.length })
            : t('clips.batch.delete')}
        />
      </button>
      <button
        type="button"
        class="btn-secondary"
        disabled={busy}
        onclick={() => {
          marked = new Set();
          askingDelete = false;
        }}
      >
        {t('clips.batch.clear')}
      </button>
    </div>
  {/if}
  <ul
    bind:this={list}
    class="content-in grid auto-rows-min grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-4"
  >
    {#each sorted as clip (key(clip))}
      {const numbers = $derived(clipStats(clip))}
      <li class="relative">
        <button
          type="button"
          class="group bg-surface-2 w-full overflow-hidden rounded-lg text-left outline-offset-2 {marked.has(
            key(clip),
          )
            ? 'ring-accent ring-2'
            : ''}"
          data-clip
          aria-pressed={marked.has(key(clip))}
          onclick={(e) => mark(clip, e)}
          ondblclick={() => edit(clip)}
          onkeydown={(e) => {
            if (e.key !== 'Enter') return;
            e.preventDefault(); // no click: Enter opens, Space only marks
            edit(clip);
          }}
        >
          <div class="bg-surface relative aspect-[9/16]">
            {#if thumbs[key(clip)]}
              <img src={thumbs[key(clip)]} alt="" class="content-in h-full w-full object-cover" />
            {:else if thumbs[key(clip)] === undefined && preferred(clip)}
              <div class="bg-line h-full animate-pulse"></div>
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
              {#if clip.source !== 'vod'}
                <span class="bg-surface text-accent-text rounded px-1 py-0.5 whitespace-nowrap">
                  {t(`clips.source.${clip.source}`)}
                </span>
              {:else}
                {t('clips.number', { n: clip.index })}
              {/if}
            </p>
            {#if numbers}
              {const said = $derived(
                t('clips.stats', {
                  views: full.format(numbers.views),
                  likes: full.format(numbers.likes),
                  comments: full.format(numbers.comments),
                  shares: full.format(numbers.shares),
                }),
              )}
              <p class="text-fg-muted mt-1 text-xs tabular-nums" {@attach tooltip(said)}>
                <span class="sr-only">{said}</span>
                <span class="flex items-center gap-1" aria-hidden="true">
                  <Eye size={13} />
                  {short.format(numbers.views)}
                  <Heart size={13} class="ml-1.5" />
                  {short.format(numbers.likes)}
                </span>
              </p>
            {/if}
          </div>
        </button>
        <button
          type="button"
          class="press absolute top-1.5 left-1.5 inline-flex items-center gap-1 rounded p-1.5 text-xs text-white {clip.posted
            ? 'bg-green-700 hover:bg-green-800'
            : 'bg-black/70 hover:bg-black'}"
          aria-label={t(clip.posted ? 'clips.posted.unmark' : 'clips.posted.mark', {
            title: clip.title,
          })}
          {@attach tooltip(t(clip.posted ? 'clips.batch.not_posted' : 'clips.batch.posted'))}
          onclick={() => togglePosted(clip)}
        >
          {#if clip.posted}
            <span in:pop><Check size={14} aria-hidden="true" /></span>
            {t('clips.posted')}
          {:else}
            <Circle size={14} aria-hidden="true" />
          {/if}
        </button>
        <button
          type="button"
          class="press absolute top-1.5 right-1.5 rounded bg-black/70 p-1.5 text-white hover:bg-black"
          aria-label={t('clips.edit.open', { title: clip.title })}
          {@attach tooltip(t('clips.edit.button'))}
          onclick={() => edit(clip)}
        >
          <Pencil size={14} aria-hidden="true" />
        </button>
      </li>
    {/each}
  </ul>
  {#if editing}
    {#key key(editing)}
      <ClipEditor clip={editing} {editors} onclose={closed} {oncaption} />
    {/key}
  {/if}
{/if}
