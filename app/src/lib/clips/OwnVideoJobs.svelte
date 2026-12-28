<script lang="ts">
  // The user's own videos in the queue (#515): the one being cut by the AI or subtitled with its
  // current step, and those still waiting. Without this the gallery would not show that they run.
  import { Captions, Hourglass, Sparkles } from '@lucide/svelte';

  import { errorText, vodsApi, type Job } from '../api';
  import { t } from '../i18n/index.svelte';
  import { formatEta } from '../vods/progress';
  import { queue } from '../vods/queue.svelte';
  import QueueBar from '../vods/QueueBar.svelte';
  import RunStepper from '../vods/RunStepper.svelte';

  let { onerror }: { onerror: (message: string) => void } = $props();

  const isOwn = (job: Job) => job.vod_id.startsWith('file:');
  const jobs = $derived(queue.jobs);
  const running = $derived(jobs.running && isOwn(jobs.running) ? jobs.running : null);
  const waiting = $derived(jobs.pending.filter(isOwn));
  const stopping = $derived(jobs.state.state === 'stopping');
  const progress = $derived(
    running && queue.progress?.vod === running.vod_id ? queue.progress : null,
  );
  const name = (job: Job) => queue.titles[job.vod_id] || job.vod_id;

  const step = $derived.by(() => {
    if (stopping) return t('vods.stopping');
    if (!progress) return t('dashboard.starting');
    if (running?.ai_cut) {
      if (progress.stage === 'select') return t('clips.own_jobs.choosing');
      // The core plans the edit at the start of `render`; percentages come once ffmpeg runs
      if (progress.stage === 'render' && progress.pct == null) return t('clips.own_jobs.planning');
    }
    return t(`vods.stage.${progress.stage}`);
  });

  async function stop() {
    try {
      queue.jobs = await vodsApi.stop();
    } catch (e) {
      onerror(errorText(e));
    }
  }

  // Pause or another job in front: the shared bar says why the own videos do not run yet.
  const showBar = $derived(jobs.state.state === 'paused' || (!running && waiting.length > 0));
</script>

{#if running || waiting.length || showBar}
  <section aria-label={t('clips.own_jobs.label')} class="mb-4 flex flex-col gap-2">
    {#if showBar}
      <QueueBar {onerror} />
    {/if}
    {#if running}
      <div class="border-accent bg-surface flex flex-col gap-3 rounded-lg border-2 px-4 py-3">
        <div class="flex items-center gap-3">
          <span class="text-accent-text shrink-0 animate-pulse motion-reduce:animate-none">
            {#if running.ai_cut}
              <Sparkles size={22} aria-hidden="true" />
            {:else}
              <Captions size={22} aria-hidden="true" />
            {/if}
          </span>
          <div class="min-w-0 flex-1" role="status">
            <p class="text-fg truncate text-sm font-medium" title={name(running)}>
              {t(running.ai_cut ? 'clips.own_jobs.cutting' : 'clips.own_jobs.subtitling', {
                name: name(running),
              })}
            </p>
            <p class="text-fg-muted text-xs">{step}</p>
          </div>
          {#if progress?.pct != null && !stopping}
            <p class="text-fg-muted text-xs tabular-nums">
              {Math.round(progress.pct)} %{progress.eta_s == null
                ? ''
                : ` · ${formatEta(progress.eta_s)}`}
            </p>
          {/if}
          <button type="button" class="btn-secondary shrink-0" disabled={stopping} onclick={stop}>
            {t('vods.stop')}
          </button>
        </div>
        <div
          role="progressbar"
          aria-label={step}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={progress?.pct == null ? undefined : Math.round(progress.pct)}
          class="bg-surface-2 h-2 overflow-hidden rounded-full"
        >
          <div
            class="bg-accent h-full rounded-full transition-[width] motion-reduce:transition-none {progress?.pct ==
            null
              ? 'w-1/3 animate-pulse motion-reduce:animate-none'
              : ''}"
            style:width={progress?.pct == null ? undefined : `${progress.pct}%`}
          ></div>
        </div>
        <RunStepper steps={queue.steps} position={queue.stepPosition} />
      </div>
    {/if}
    {#if waiting.length}
      <ul class="flex flex-col gap-2">
        {#each waiting as job, i (i)}
          <li
            class="border-line text-fg-muted flex items-center gap-3 rounded-lg border border-dashed px-4 py-2 text-sm"
          >
            <Hourglass size={16} class="shrink-0" aria-hidden="true" />
            <span class="min-w-0 truncate" title={name(job)}>
              {t(job.ai_cut ? 'clips.own_jobs.waiting_cut' : 'clips.own_jobs.waiting_subtitles', {
                name: name(job),
              })}
            </span>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
{/if}
