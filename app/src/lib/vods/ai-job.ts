// What a running job is doing, in words (#515, #554): an AI edit has steps of its own that the
// core's stages do not name.
import type { Job } from '../api';
import { t } from '../i18n/index.svelte';
import type { Progress } from './queue.svelte';

export type JobStep = {
  text: string;
  /** Null while there is nothing to measure, e.g. while the AI thinks. */
  pct: number | null;
};

/**
 * The AI plans an edit: the core does that at the start of `render` and stays at 0 % until the
 * first shot is done.
 */
export const isPlanning = (job: Job | null | undefined, progress: Progress): boolean =>
  !!job?.ai_cut && progress.stage === 'render' && !progress.pct;

/** The current step of `job`; `progress` is null until its first event. */
export function jobStep(job: Job | null | undefined, progress: Progress | null): JobStep {
  if (!progress) return { text: t('dashboard.starting'), pct: null };
  const { stage, pct } = progress;
  if (isPlanning(job, progress)) return { text: t('clips.own_jobs.planning'), pct: null };
  if (job?.ai_cut && stage === 'select') return { text: t('clips.own_jobs.choosing'), pct };
  return { text: t(`vods.stage.${stage}`), pct };
}

/** The clips a job works on, as `<vod_id>#<index>`; a Twitch clip is its own first clip. */
export function jobClips(job: Job): string[] {
  if (job.vod_id.startsWith('file:')) return [];
  const clips = job.vod_id.startsWith('clip:') ? [1] : job.clips;
  return clips.map((index) => `${job.vod_id}#${index}`);
}
