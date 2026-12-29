<script lang="ts" module>
  import type { TwitchClipList } from '../api';

  /** The last list per period, so switching tabs does not ask Twitch again. Not reactive: the
   * view shows a copy in its own state. */
  let cache: Record<number, TwitchClipList> = {};

  /** Reset for tests. */
  export function resetTwitchClips() {
    cache = {};
  }
</script>

<script lang="ts">
  // The channel's Twitch clips (#136): pick a period, select clips and render them like VOD clips.
  import { onMount } from 'svelte';

  import { errorText, twitchClipId, twitchClipsApi, type TwitchClip } from '../api';
  import SwapText from '../components/SwapText.svelte';
  import Skeleton from '../components/Skeleton.svelte';
  import { i18n, t } from '../i18n/index.svelte';
  import { nav } from '../nav.svelte';
  import { failureText } from './failure';
  import QueueBar from './QueueBar.svelte';
  import { queue } from './queue.svelte';
  import { Selection } from './selection';

  /** Periods offered, in days; 3650 stands for all time (the core lists all clips above 30). */
  const PERIODS = [1, 7, 30, 3650] as const;
  type Period = (typeof PERIODS)[number];
  type Sort = 'views' | 'date';

  let days = $state<Period>(7);
  let sort = $state<Sort>('views');
  let list = $state<TwitchClipList | null>(null);
  let loading = $state(false);
  let error = $state('');
  let notice = $state('');
  const selection = new Selection();
  let selected = $state(new Set<string>());

  const clips = $derived.by(() => {
    const all = [...(list?.clips ?? [])];
    return sort === 'date'
      ? all.sort((a, b) => (b.created_at ?? 0) - (a.created_at ?? 0))
      : all.sort((a, b) => b.views - a.views);
  });
  const order = $derived(clips.map((c) => c.slug));
  const allSelected = $derived(order.length > 0 && order.every((s) => selected.has(s)));

  function show(next: TwitchClipList) {
    list = next;
    selected = selection.keep(next.clips.map((c) => c.slug));
    for (const c of next.clips) queue.titles[twitchClipId(c.slug)] = c.title || c.slug;
  }

  async function load(refresh = false) {
    error = '';
    const cached = cache[days];
    if (cached && !refresh) {
      show(cached);
      loading = false;
      return;
    }
    if (!cached) list = null; // the clips of another period
    const period = days;
    loading = true;
    try {
      const next = await twitchClipsApi.list(period);
      cache[period] = next;
      if (period === days) show(next);
    } catch (e) {
      if (period === days) error = errorText(e);
    } finally {
      if (period === days) loading = false;
    }
  }

  function choose(period: Period) {
    days = period;
    notice = '';
    void load();
  }

  async function render() {
    const slugs = order.filter((s) => selected.has(s));
    error = '';
    try {
      queue.jobs = await twitchClipsApi.enqueue(slugs);
      notice = t('vods.queued_n', { n: slugs.length });
      selected = selection.toggleAll([]);
    } catch (e) {
      error = errorText(e);
    }
  }

  function onRowKey(event: KeyboardEvent, index: number) {
    const move = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    if (move) {
      event.preventDefault();
      document.getElementById(`tclip-${order[index + move]}`)?.focus();
    } else if (event.key === 'a' && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      selected = selection.toggleAll(order);
    }
  }

  const dateFormat = $derived(
    new Intl.DateTimeFormat(i18n.locale, { dateStyle: 'medium', timeStyle: 'short' }),
  );
  const numberFormat = $derived(new Intl.NumberFormat(i18n.locale));

  const tones: Record<TwitchClip['status'], string> = {
    open: 'text-fg-muted',
    queued: 'text-accent-text',
    running: 'text-accent-text',
    done: 'text-success',
    error: 'text-danger',
  };

  onMount(() => {
    const stop = queue.onChanges((changes) => {
      for (const c of changes) {
        for (const l of [list, ...Object.values(cache)]) {
          const clip = l?.clips.find((x) => twitchClipId(x.slug) === c.vod_id);
          if (!clip || c.ai_cut || c.status === 'review') continue;
          clip.status = c.status;
          clip.error = c.error;
          if (c.out_dir) clip.out_dir = c.out_dir;
        }
      }
    });
    void queue.start();
    void load();
    return stop;
  });
</script>

<div class="flex flex-col gap-4">
  <div class="flex flex-wrap items-center gap-3">
    <div role="group" aria-label={t('tclips.period')} class="flex gap-1">
      {#each PERIODS as period (period)}
        <button
          type="button"
          class={days === period ? 'btn-primary' : 'btn-secondary'}
          aria-pressed={days === period}
          onclick={() => choose(period)}
        >
          {t(`tclips.period.${period}`)}
        </button>
      {/each}
    </div>
    <label class="text-fg-muted flex items-center gap-2 text-sm">
      {t('tclips.sort')}
      <select class="input w-auto" bind:value={sort}>
        <option value="views">{t('tclips.sort.views')}</option>
        <option value="date">{t('tclips.sort.date')}</option>
      </select>
    </label>
    <button
      type="button"
      class="btn-secondary ml-auto"
      disabled={loading}
      onclick={() => load(true)}
    >
      <SwapText text={loading ? t('tclips.loading') : t('vods.refresh')} />
    </button>
  </div>

  <QueueBar onerror={(m) => (error = m)} />

  {#if error}
    <p role="alert" class="text-danger text-sm break-words">{error}</p>
  {:else if notice}
    <p role="status" class="text-fg-muted text-sm">
      {notice}
      <button type="button" class="text-accent-text ml-1 underline" onclick={() => nav.go('clips')}>
        {t('tclips.to_gallery')}
      </button>
    </p>
  {/if}

  {#if list && selected.size}
    <div class="bg-surface-2 flex flex-wrap items-center gap-2 rounded-lg px-4 py-2">
      <p class="text-fg mr-auto text-sm">
        <SwapText digits text={t('vods.selected', { n: selected.size })} />
      </p>
      <button
        type="button"
        class="btn-primary"
        disabled={queue.jobs.state.state === 'paused'}
        onclick={render}
      >
        {t('tclips.render')}
      </button>
      <button
        type="button"
        class="btn-secondary"
        onclick={() => (selected = selection.toggleAll([]))}
      >
        {t('vods.clear')}
      </button>
    </div>
  {/if}

  {#if loading && !clips.length}
    <Skeleton shape="rows" label={t('tclips.loading')} />
  {:else if list && !clips.length}
    <p class="text-fg-muted text-sm">{t('tclips.none')}</p>
  {:else if list}
    <table class="content-in w-full table-fixed border-collapse text-sm">
      <thead>
        <tr class="text-fg-muted border-line border-b text-left text-xs">
          <th class="w-10 py-2 pl-2">
            <input
              type="checkbox"
              aria-label={t('tclips.select_all')}
              checked={allSelected}
              indeterminate={selected.size > 0 && !allSelected}
              onchange={() => (selected = selection.toggleAll(order))}
            />
          </th>
          <th class="py-2 font-medium">{t('vods.col.title')}</th>
          <th class="w-44 py-2 font-medium">{t('tclips.col.date')}</th>
          <th class="w-20 py-2 font-medium">{t('vods.col.duration')}</th>
          <th class="w-24 py-2 text-right font-medium">{t('tclips.col.views')}</th>
          <th class="w-32 py-2 pr-2 pl-4 font-medium">{t('vods.col.status')}</th>
        </tr>
      </thead>
      <tbody>
        {#each clips as clip, i (clip.slug)}
          <tr class={['border-line border-b', { 'bg-surface-2': selected.has(clip.slug) }]}>
            <td class="py-2 pl-2">
              <input
                id={`tclip-${clip.slug}`}
                type="checkbox"
                aria-label={clip.title || clip.slug}
                checked={selected.has(clip.slug)}
                onclick={(e) => (selected = selection.toggle(order, clip.slug, e.shiftKey))}
                onkeydown={(e) => onRowKey(e, i)}
              />
            </td>
            <td class="text-fg py-2 pr-4">
              <p class="truncate" title={clip.title}>{clip.title || clip.slug}</p>
              {#if clip.status === 'error' && clip.error}
                <p class="text-danger truncate text-xs" title={clip.error}>
                  {failureText(clip.error)}
                </p>
              {/if}
            </td>
            <td class="text-fg-muted py-2 pr-4 whitespace-nowrap">
              {clip.created_at == null ? '—' : dateFormat.format(clip.created_at)}
            </td>
            <td class="text-fg-muted py-2 pr-4 whitespace-nowrap tabular-nums">
              {clip.duration_s == null ? '—' : `${Math.round(clip.duration_s)} s`}
            </td>
            <td class="text-fg-muted py-2 text-right whitespace-nowrap tabular-nums">
              {numberFormat.format(clip.views)}
            </td>
            <td class={`py-2 pr-2 pl-4 whitespace-nowrap ${tones[clip.status]}`}>
              {t(`vods.status.${clip.status}`)}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
    <p class="text-fg-muted text-xs">{t('tclips.keyboard_hint')}</p>
  {/if}
</div>
