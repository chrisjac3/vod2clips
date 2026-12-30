<script lang="ts">
  import { Hourglass, ListVideo, Sparkles } from '@lucide/svelte';
  import { onMount, untrack } from 'svelte';

  import {
    clipsApi,
    errorText,
    setupApi,
    usageApi,
    vodsApi,
    type Job,
    type UsageSummary,
    type UsageTotals,
  } from '../api';
  import CameraPrompt from '../camera/CameraPrompt.svelte';
  import EmptyState from '../components/EmptyState.svelte';
  import ProgressBar from '../components/ProgressBar.svelte';
  import SwapText from '../components/SwapText.svelte';
  import { i18n, t } from '../i18n/index.svelte';
  import { toast } from '../toast.svelte';
  import { nav } from '../nav.svelte';
  import { jobClips, jobStep } from '../vods/ai-job';
  import { queue } from '../vods/queue.svelte';
  import { formatEta, formatSpeed } from '../vods/progress';
  import RunStepper from '../vods/RunStepper.svelte';

  let usage = $state<UsageSummary | null>(null);
  /** The usage cards are opt-in (#166); read from the settings on each visit. */
  let showUsage = $state(false);
  let error = $state('');

  const jobs = $derived(queue.jobs);
  const runningId = $derived(queue.runningId);
  const progress = $derived(queue.progress?.vod === runningId ? queue.progress : null);
  const title = $derived(runningId ? queue.titles[runningId] || runningId : '');
  const step = $derived(jobStep(jobs.running, progress));

  /** The running AI edit (#554). */
  const aiJob = $derived(runningId && jobs.running?.ai_cut ? jobs.running : null);
  /** Shown one by one; the number of all waiting jobs is in the card. */
  const aiWaiting = $derived(jobs.pending.filter((j) => j.ai_cut).slice(0, 5));

  /** Titles of the gallery's clips, by `jobClips`. */
  let clipTitles = $state<Record<string, string>>({});
  const aiClips = $derived(
    [...(aiJob ? [aiJob] : []), ...aiWaiting].flatMap(jobClips).sort().join(' '),
  );
  $effect(() => {
    if (!aiClips) return;
    clipsApi
      .list()
      .then((clips) => {
        const found = clips.map((c) => [`${c.vod_id}#${c.index}`, c.title]);
        untrack(() => (clipTitles = Object.fromEntries(found)));
      })
      .catch(() => undefined); // the numbers are shown instead
  });
  /** What the AI cuts: the clips by title, or the own video by its file name. */
  function aiName(job: Job): string {
    const names = jobClips(job).map((key) => {
      const number = t('dashboard.ai_clip', { n: key.split('#').at(-1) ?? '' });
      return clipTitles[key] || (job.vod_id.startsWith('clip:') ? job.title : null) || number;
    });
    return names.join(', ') || queue.titles[job.vod_id] || job.vod_id;
  }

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
        toast(t('vods.queued_n', { n: await queue.processOpen() }));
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
          <p class="text-fg-muted truncate text-xs">
            {aiJob?.clips.length ? t('dashboard.ai_from', { title }) : t('dashboard.current')}
          </p>
          <h2 id="job-title" class="text-fg flex items-center gap-2 text-base font-medium">
            {#if aiJob}
              {const name = $derived(t('clips.own_jobs.cutting', { name: aiName(aiJob) }))}
              <Sparkles size={18} class="text-accent-text shrink-0" aria-hidden="true" />
              <span class="min-w-0 truncate" title={name}>{name}</span>
            {:else}
              <span class="min-w-0 truncate">{title}</span>
            {/if}
          </h2>
        </div>
        <button
          type="button"
          class="btn-secondary"
          disabled={jobs.state.state === 'stopping'}
          onclick={() => act(vodsApi.stop)}
        >
          <SwapText text={jobs.state.state === 'stopping' ? t('vods.stopping') : t('vods.stop')} />
        </button>
      </div>
      <div aria-live="polite" class="flex flex-col gap-1.5">
        <div class="flex items-baseline gap-3 text-sm">
          <span
            class={['text-fg', { shimmer: step.pct == null && jobs.state.state === 'running' }]}
          >
            <SwapText text={step.text} />
          </span>
          {#if progress?.speed != null}
            <span class="text-fg-muted text-xs">{formatSpeed(progress.speed, progress.unit)}</span>
          {/if}
          {#if progress?.eta_s != null}
            <span class="text-fg-muted text-xs">{formatEta(progress.eta_s)}</span>
          {/if}
          {#if step.pct != null}
            <span class="text-fg-muted ml-auto tabular-nums">{Math.round(step.pct)} %</span>
          {/if}
        </div>
        <ProgressBar label={step.text} pct={step.pct} class="bg-surface h-2" />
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

  {#if aiWaiting.length}
    <ul class="flex flex-col gap-2" aria-label={t('dashboard.ai_waiting')}>
      {#each aiWaiting as job, i (i)}
        {const text = $derived(t('clips.own_jobs.waiting_cut', { name: aiName(job) }))}
        <li
          class="border-line text-fg-muted flex items-center gap-3 rounded-lg border border-dashed px-4 py-2 text-sm"
        >
          <Hourglass size={16} class="shrink-0" aria-hidden="true" />
          <span class="min-w-0 truncate" title={text}>{text}</span>
        </li>
      {/each}
    </ul>
  {/if}

  {#if error}
    <p role="alert" class="text-danger text-sm break-words">{error}</p>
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
                <SwapText
                  digits
                  text={numbers.format(
                    card.totals.input +
                      card.totals.output +
                      card.totals.cache_read +
                      card.totals.cache_write,
                  )}
                />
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
