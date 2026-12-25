<script lang="ts">
  import { ListVideo } from '@lucide/svelte';
  import { onMount } from 'svelte';

  import {
    errorText,
    setupApi,
    usageApi,
    vodsApi,
    type UsageSummary,
    type UsageTotals,
  } from '../api';
  import CameraPrompt from '../camera/CameraPrompt.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import { i18n, t } from '../i18n/index.svelte';
  import { nav } from '../nav.svelte';
  import { queue } from '../vods/queue.svelte';
  import { formatEta, formatSpeed } from '../vods/progress';
  import RunStepper from '../vods/RunStepper.svelte';

  let usage = $state<UsageSummary | null>(null);
  /** The usage cards are opt-in (#166); read from the settings on each visit. */
  let showUsage = $state(false);
  let error = $state('');
  let notice = $state('');

  const jobs = $derived(queue.jobs);
  const runningId = $derived(queue.runningId);
  const progress = $derived(queue.progress?.vod === runningId ? queue.progress : null);
  const title = $derived(runningId ? queue.titles[runningId] || runningId : '');

  async function loadUsage() {
    if (!showUsage) return;
    try {
      usage = await usageApi.summary();
    } catch {
      usage = null; // the cards are optional; the job panel works without them
    }
  }

  async function act(action: () => Promise<unknown>) {
    error = '';
    notice = '';
    try {
      await action();
    } catch (e) {
      error = errorText(e);
    }
  }

  /** Twitch is asked which VODs are still live before the open ones are queued. */
  let starting = $state(false);
  const processOpen = () =>
    act(async () => {
      starting = true;
      try {
        notice = t('vods.queued_n', { n: await queue.processOpen() });
      } finally {
        starting = false;
      }
    });

  const numbers = $derived(new Intl.NumberFormat(i18n.locale, { notation: 'compact' }));
  const dollars = $derived(
    new Intl.NumberFormat(i18n.locale, { style: 'currency', currency: 'USD' }),
  );
  const cards = $derived<{ key: string; totals: UsageTotals | null }[]>(
    usage
      ? [
          { key: 'dashboard.usage.run', totals: usage.current_run },
          { key: 'dashboard.usage.5h', totals: usage.last_5h },
          { key: 'dashboard.usage.today', totals: usage.today },
          { key: 'dashboard.usage.7d', totals: usage.last_7_days },
        ]
      : [],
  );

  // Usage changes when a VOD's selection finishes; reload on every queue change.
  $effect(() => {
    void jobs;
    void loadUsage();
  });

  onMount(() => {
    void queue.start();
    // Titles for the running VOD; without a channel yet there is nothing to show.
    vodsApi
      .list()
      .then((list) => queue.learnTitles(list.vods))
      .catch(() => undefined);
    setupApi
      .settingsLoad()
      .then((s) => {
        showUsage = s.config.app.show_usage === true;
        void loadUsage();
      })
      .catch(() => undefined);
    const timer = setInterval(() => void loadUsage(), 60_000);
    return () => clearInterval(timer);
  });
</script>

<div class="flex flex-col gap-6">
  <CameraPrompt />
  {#if jobs.state.state === 'paused'}
    <div role="alert" class="border-warning flex items-center gap-3 rounded-lg border px-4 py-3">
      <p class="text-fg flex-1 text-sm">{t('vods.paused', { reason: jobs.state.reason })}</p>
      <button type="button" class="btn-secondary" onclick={() => act(vodsApi.resume)}>
        {t('vods.resume')}
      </button>
    </div>
  {/if}

  {#if runningId}
    <section
      aria-labelledby="job-title"
      class="bg-surface-2 flex flex-col gap-3 rounded-lg px-5 py-4"
    >
      <div class="flex items-start gap-4">
        <div class="min-w-0 flex-1">
          <p class="text-fg-muted text-xs">{t('dashboard.current')}</p>
          <h2 id="job-title" class="text-fg truncate text-base font-medium">{title}</h2>
        </div>
        <button
          type="button"
          class="btn-secondary"
          disabled={jobs.state.state === 'stopping'}
          onclick={() => act(vodsApi.stop)}
        >
          {jobs.state.state === 'stopping' ? t('vods.stopping') : t('vods.stop')}
        </button>
      </div>
      <div aria-live="polite" class="flex flex-col gap-1.5">
        <div class="flex items-baseline gap-3 text-sm">
          <span class="text-fg">
            {progress ? t(`vods.stage.${progress.stage}`) : t('dashboard.starting')}
          </span>
          {#if progress?.speed != null}
            <span class="text-fg-muted text-xs">{formatSpeed(progress.speed, progress.unit)}</span>
          {/if}
          {#if progress?.eta_s != null}
            <span class="text-fg-muted text-xs">{formatEta(progress.eta_s)}</span>
          {/if}
          {#if progress?.pct != null}
            <span class="text-fg-muted ml-auto tabular-nums">{Math.round(progress.pct)} %</span>
          {/if}
        </div>
        <div
          role="progressbar"
          aria-label={progress ? t(`vods.stage.${progress.stage}`) : t('dashboard.starting')}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={progress?.pct == null ? undefined : Math.round(progress.pct)}
          class="bg-surface h-2 overflow-hidden rounded-full"
        >
          <div
            class="bg-accent h-full rounded-full transition-[width] motion-reduce:transition-none"
            style:width="{progress?.pct ?? 0}%"
          ></div>
        </div>
      </div>
      <RunStepper steps={queue.steps} position={queue.stepPosition} />
      {#if jobs.pending.length}
        <p class="text-fg-muted text-xs">{t('vods.waiting', { n: jobs.pending.length })}</p>
      {/if}
    </section>
  {:else}
    <EmptyState icon={ListVideo} title={t('dashboard.idle')} body={t('dashboard.idle_body')} />
    <div class="-mt-2 flex justify-center gap-2">
      <button
        type="button"
        class="btn-primary"
        disabled={starting || jobs.state.state === 'paused'}
        onclick={processOpen}
      >
        {t('vods.process_open')}
      </button>
      <button type="button" class="btn-secondary" onclick={() => nav.go('vods')}>
        {t('dashboard.to_vods')}
      </button>
    </div>
  {/if}

  {#if error}
    <p role="alert" class="text-danger text-sm break-words">{error}</p>
  {:else if notice}
    <p role="status" class="text-fg-muted text-center text-sm">{notice}</p>
  {/if}

  {#if cards.length}
    <section aria-labelledby="usage-title">
      <h2 id="usage-title" class="text-fg mb-3 text-sm font-medium">{t('dashboard.usage')}</h2>
      <ul class="grid grid-cols-2 gap-3 lg:grid-cols-4">
        {#each cards as card (card.key)}
          <li class="bg-surface-2 rounded-lg px-4 py-3">
            <p class="text-fg-muted text-xs">{t(card.key as Parameters<typeof t>[0])}</p>
            {#if card.totals}
              <p class="text-fg mt-1 text-lg font-medium tabular-nums">
                {numbers.format(
                  card.totals.input +
                    card.totals.output +
                    card.totals.cache_read +
                    card.totals.cache_write,
                )}
                <span class="text-fg-muted text-xs font-normal">{t('dashboard.tokens')}</span>
              </p>
              <p class="text-fg-muted text-xs tabular-nums">
                {t('dashboard.calls', { n: card.totals.calls })} · {dollars.format(
                  card.totals.cost_usd,
                )}
              </p>
            {:else}
              <p class="text-fg-muted mt-1 text-lg">—</p>
            {/if}
          </li>
        {/each}
      </ul>
      <p class="text-fg-muted mt-2 text-xs">{t('dashboard.usage_hint')}</p>
    </section>
  {/if}
</div>
