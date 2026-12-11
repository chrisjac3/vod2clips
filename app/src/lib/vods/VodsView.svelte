<script lang="ts">
  import { onMount } from 'svelte';

  import { errorText, vodsApi, type JobsSnapshot, type Vod, type VodList } from '../api';
  import { i18n, t } from '../i18n/index.svelte';
  import { nav } from '../nav.svelte';
  import { queue } from './queue.svelte';
  import QueueBar from './QueueBar.svelte';
  import ReviewView from './ReviewView.svelte';
  import TwitchClipsView from './TwitchClipsView.svelte';
  import { Selection } from './selection';

  let list = $state<VodList | null>(null);
  let loading = $state(false);
  let error = $state('');
  let notice = $state('');
  const selection = new Selection();
  let selected = $state(new Set<string>());
  let reviewing = $state<Vod | null>(null);
  /** VODs or the channel's Twitch clips (#136). */
  let tab = $state<'vods' | 'twitch_clips'>('vods');

  const vods = $derived(list?.vods ?? []);
  const order = $derived(vods.map((v) => v.id));
  const live = $derived(new Set(queue.live));
  const jobs = $derived(queue.jobs);
  const allSelected = $derived(order.length > 0 && order.every((id) => selected.has(id)));
  const processable = $derived(queue.processable(vods));

  $effect(() => {
    if (!nav.review || !list) return;
    const id = nav.takeReview();
    reviewing = list.vods.find((v) => v.id === id) ?? null;
  });

  function closeReview(message?: string) {
    reviewing = null;
    error = '';
    notice = message ?? '';
  }

  function show(next: VodList) {
    list = next;
    selected = selection.keep(order);
    queue.titles = {
      ...queue.titles,
      ...Object.fromEntries(next.vods.map((v) => [v.id, v.title])),
    };
    // Only a refresh from Twitch knows which VODs are live.
    if (next.source !== 'db') queue.live = next.live;
  }

  async function load() {
    try {
      show(await vodsApi.list());
    } catch (e) {
      error = errorText(e);
    }
  }

  async function refresh() {
    loading = true;
    error = '';
    try {
      show(await vodsApi.refresh());
      queue.refreshed = true;
    } catch (e) {
      error = errorText(e);
    } finally {
      loading = false;
    }
  }

  async function act(action: () => Promise<unknown>) {
    error = '';
    notice = '';
    try {
      const result = await action();
      if (result && typeof result === 'object' && 'state' in result) {
        queue.jobs = result as JobsSnapshot;
      }
    } catch (e) {
      error = errorText(e);
    }
  }

  function queueSelected(reselect: boolean) {
    const ids = order.filter((id) => selected.has(id) && !live.has(id));
    void act(() => vodsApi.enqueue(ids, reselect));
    selected = selection.toggleAll([]);
  }

  async function processOpen() {
    error = '';
    try {
      notice = t('vods.queued_n', { n: await queue.processOpen(vods) });
    } catch (e) {
      error = errorText(e);
    }
  }

  function onRowKey(event: KeyboardEvent, index: number) {
    const move = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    if (move) {
      event.preventDefault();
      document.getElementById(`vod-${order[index + move]}`)?.focus();
    } else if (event.key === 'a' && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      selected = selection.toggleAll(order);
    }
  }

  function onCheck(event: MouseEvent | KeyboardEvent, id: string) {
    selected = selection.toggle(order, id, event.shiftKey);
  }

  const dateFormat = $derived(
    new Intl.DateTimeFormat(i18n.locale, { dateStyle: 'medium', timeStyle: 'short' }),
  );
  function duration(s: number | null): string {
    if (s == null) return '—';
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    return h ? `${h} h ${String(m).padStart(2, '0')} min` : `${m} min`;
  }

  function statusOf(vod: Vod): { key: string; tone: string } {
    const active = vod.status === 'running' || vod.status === 'queued';
    if (live.has(vod.id) && !active) return { key: 'vods.status.live', tone: 'text-warning' };
    const tones: Record<Vod['status'], string> = {
      open: 'text-fg-muted',
      queued: 'text-accent-text',
      running: 'text-accent-text',
      review: 'text-warning',
      done: 'text-success',
      error: 'text-danger',
    };
    return { key: `vods.status.${vod.status}`, tone: tones[vod.status] };
  }

  onMount(() => {
    const stop = queue.onChanges((changes) => {
      if (!list) return;
      for (const c of changes) {
        const vod = list.vods.find((v) => v.id === c.vod_id);
        if (!vod) continue;
        vod.status = c.status;
        vod.error = c.error;
        if (c.out_dir) vod.out_dir = c.out_dir;
      }
    });
    void queue.start();
    void load().then(() => {
      if (!queue.refreshed && !error) void refresh();
    });
    return stop;
  });
</script>

{#if reviewing}
  <ReviewView vod={reviewing} onclose={closeReview} />
{/if}
<div class="flex flex-col gap-4" hidden={!!reviewing}>
  <div role="tablist" aria-label={t('vods.tabs')} class="border-line flex gap-1 border-b">
    {#each ['vods', 'twitch_clips'] as const as id (id)}
      <button
        type="button"
        role="tab"
        id={`tab-${id}`}
        aria-selected={tab === id}
        aria-controls={`panel-${id}`}
        class="-mb-px border-b-2 px-3 py-2 text-sm {tab === id
          ? 'border-accent text-fg'
          : 'text-fg-muted hover:text-fg border-transparent'}"
        onclick={() => (tab = id)}
      >
        {t(`vods.tab.${id}`)}
      </button>
    {/each}
  </div>

  {#if tab === 'twitch_clips'}
    <div role="tabpanel" id="panel-twitch_clips" aria-labelledby="tab-twitch_clips">
      <TwitchClipsView />
    </div>
  {:else}
    <div role="tabpanel" id="panel-vods" aria-labelledby="tab-vods" class="flex flex-col gap-4">
      <div class="flex flex-wrap items-center gap-3">
        <p class="text-fg-muted text-sm">
          {#if list}
            {t('vods.channel', { channel: list.channel })}
          {/if}
        </p>
        <div class="ml-auto flex gap-2">
          <button type="button" class="btn-secondary" disabled={loading} onclick={refresh}>
            {loading ? t('vods.refreshing') : t('vods.refresh')}
          </button>
          <button
            type="button"
            class="btn-primary"
            disabled={processable.length === 0 || jobs.state.state === 'paused'}
            onclick={processOpen}
          >
            {t('vods.process_open')}
          </button>
        </div>
      </div>

      <QueueBar onerror={(m) => (error = m)} />

      {#if error}
        <p role="alert" class="text-danger text-sm break-words">{error}</p>
      {:else if notice}
        <p role="status" class="text-fg-muted text-sm">{notice}</p>
      {/if}

      {#if selected.size}
        <div class="bg-surface-2 flex flex-wrap items-center gap-2 rounded-lg px-4 py-2">
          <p class="text-fg mr-auto text-sm">{t('vods.selected', { n: selected.size })}</p>
          <button type="button" class="btn-primary" onclick={() => queueSelected(false)}>
            {t('vods.queue')}
          </button>
          <button type="button" class="btn-secondary" onclick={() => queueSelected(true)}>
            {t('vods.reselect')}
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

      {#if list && vods.length === 0}
        <p class="text-fg-muted text-sm">{loading ? t('vods.refreshing') : t('vods.none')}</p>
      {:else if vods.length}
        <table class="w-full table-fixed border-collapse text-sm">
          <thead>
            <tr class="text-fg-muted border-line border-b text-left text-xs">
              <th class="w-10 py-2 pl-2">
                <input
                  type="checkbox"
                  aria-label={t('vods.select_all')}
                  checked={allSelected}
                  onchange={() => (selected = selection.toggleAll(order))}
                />
              </th>
              <th class="py-2 font-medium">{t('vods.col.title')}</th>
              <th class="w-44 py-2 font-medium">{t('vods.col.date')}</th>
              <th class="w-28 py-2 font-medium">{t('vods.col.duration')}</th>
              <th class="w-32 py-2 pr-2 font-medium">{t('vods.col.status')}</th>
            </tr>
          </thead>
          <tbody>
            {#each vods as vod, i (vod.id)}
              {@const status = statusOf(vod)}
              <tr class="border-line border-b" class:bg-surface-2={selected.has(vod.id)}>
                <td class="py-2 pl-2">
                  <input
                    id={`vod-${vod.id}`}
                    type="checkbox"
                    aria-label={vod.title || vod.id}
                    checked={selected.has(vod.id)}
                    onclick={(e) => onCheck(e, vod.id)}
                    onkeydown={(e) => onRowKey(e, i)}
                  />
                </td>
                <td class="text-fg py-2 pr-4">
                  <p class="truncate" title={vod.title}>{vod.title || vod.id}</p>
                  {#if vod.status === 'error' && vod.error}
                    <p class="text-danger truncate text-xs" title={vod.error}>{vod.error}</p>
                  {/if}
                </td>
                <td class="text-fg-muted py-2 pr-4 whitespace-nowrap">
                  {vod.created_at == null ? '—' : dateFormat.format(vod.created_at)}
                </td>
                <td class="text-fg-muted py-2 pr-4 whitespace-nowrap">
                  {duration(vod.duration_s)}
                </td>
                <td class={`py-2 pr-2 whitespace-nowrap ${status.tone}`}>
                  {t(status.key as Parameters<typeof t>[0])}
                  {#if vod.status === 'review' || vod.status === 'done'}
                    <button
                      type="button"
                      class="text-accent-text ml-1 text-xs underline"
                      onclick={() => (reviewing = vod)}
                    >
                      {vod.status === 'review' ? t('vods.review') : t('vods.edit')}
                    </button>
                  {/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
        <p class="text-fg-muted text-xs">{t('vods.keyboard_hint')}</p>
      {/if}
    </div>
  {/if}
</div>
