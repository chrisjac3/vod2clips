<script lang="ts">
  // The running job (VOD or Twitch clip) with its stage and a stop button, or the paused queue.
  import { errorText, vodsApi, type JobsSnapshot } from '../api';
  import { t } from '../i18n/index.svelte';
  import { jobStep } from './ai-job';
  import { formatEta, formatSpeed } from './progress';
  import { queue } from './queue.svelte';
  import RunStepper from './RunStepper.svelte';

  let { onerror }: { onerror: (message: string) => void } = $props();

  const jobs = $derived(queue.jobs);
  const progress = $derived(queue.progress);
  const runningId = $derived(queue.runningId);
  const step = $derived(jobStep(jobs.running, progress));
  // Not while it is stopping
  const running = $derived(jobs.state.state === 'running');

  async function act(action: () => Promise<JobsSnapshot>) {
    try {
      queue.jobs = await action();
    } catch (e) {
      onerror(errorText(e));
    }
  }
</script>

{#if jobs.state.state === 'paused'}
  <div role="alert" class="border-warning flex items-center gap-3 rounded-lg border px-4 py-3">
    <p class="text-fg flex-1 text-sm">
      {t('vods.paused', { reason: jobs.state.reason })}
    </p>
    <button type="button" class="btn-secondary" onclick={() => act(vodsApi.resume)}>
      {t('vods.resume')}
    </button>
  </div>
{:else if runningId}
  <div class="bg-surface-2 flex items-center gap-3 rounded-lg px-4 py-3" aria-live="polite">
    <div class="min-w-0 flex-1">
      <p class="text-fg truncate text-sm">
        <span class={{ shimmer: running && progress?.vod !== runningId }}>
          {jobs.state.state === 'stopping'
            ? t('vods.stopping')
            : t('vods.processing', { title: queue.titles[runningId] || runningId })}
        </span>
      </p>
      {#if progress?.vod === runningId}
        <p class="text-fg-muted text-xs tabular-nums">
          <span class={{ shimmer: running && step.pct == null }}>
            {[
              step.text,
              step.pct == null ? null : `${Math.round(step.pct)} %`,
              progress.eta_s == null ? null : formatEta(progress.eta_s),
              progress.speed == null ? null : formatSpeed(progress.speed, progress.unit),
            ]
              .filter(Boolean)
              .join(' · ')}
          </span>
        </p>
      {/if}
    </div>
    <RunStepper steps={queue.steps} position={queue.stepPosition} compact />
    {#if jobs.pending.length}
      <p class="text-fg-muted text-xs">{t('vods.waiting', { n: jobs.pending.length })}</p>
    {/if}
    <button
      type="button"
      class="btn-secondary"
      disabled={jobs.state.state === 'stopping'}
      onclick={() => act(vodsApi.stop)}
    >
      {t('vods.stop')}
    </button>
  </div>
{/if}
