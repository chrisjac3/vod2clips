// The steps of the running job as a stepper (#171): which are done, skipped, running or still to
// come, from the core's `stage` events.
import type { StageName } from '../api';

export type StepState = 'done' | 'skipped' | 'current' | 'todo';
export type Step = { stage: StageName; state: StepState };

/** A VOD run in the core's order. The facecam is found inside `render`. */
const VOD: StageName[] = [
  'download',
  'audio',
  'transcribe',
  'select',
  'render',
  'resolve',
  'cleanup',
];
/** `--select-only` stops after choosing the clips, for the review. */
const SELECT_ONLY: StageName[] = ['download', 'audio', 'transcribe', 'select'];
/** A Twitch clip (#136) is the selection itself and keeps nothing to clean up. */
const TWITCH_CLIP: StageName[] = ['download', 'audio', 'transcribe', 'render', 'resolve'];

/** The AI edits clips that were rendered before (ADR 0013): transcript and selection are there, and
 * the edit gets no Resolve package. The audio is only analysed again when the VOD was kept. */
const AI_EDIT: StageName[] = ['download', 'audio', 'render', 'cleanup'];
/** The same for a Twitch clip; its transcript may be missing. */
const AI_EDIT_TWITCH: StageName[] = ['download', 'audio', 'transcribe', 'render'];

/** An own video (#230) only gets subtitles. */
const OWN_VIDEO: StageName[] = ['audio', 'transcribe', 'render'];
/** The AI makes a clip from an own video (#473): it may choose a passage first. */
const OWN_CUT: StageName[] = ['audio', 'transcribe', 'select', 'render'];

/** The steps a job will go through. */
export function planFor(jobId: string, selectOnly: boolean, aiCut = false): StageName[] {
  if (jobId.startsWith('clip:')) return aiCut ? AI_EDIT_TWITCH : TWITCH_CLIP;
  if (jobId.startsWith('file:')) return aiCut ? OWN_CUT : OWN_VIDEO;
  if (aiCut) return AI_EDIT;
  return selectOnly ? SELECT_ONLY : VOD;
}

/** Follows the `stage` events of one job. */
export class RunSteps {
  readonly jobId: string;
  readonly plan: StageName[];
  #states = new Map<StageName, StepState>();

  constructor(jobId: string, selectOnly: boolean, aiCut = false) {
    this.jobId = jobId;
    this.plan = planFor(jobId, selectOnly, aiCut);
  }

  /** A `stage` event; stages outside the plan (e.g. `list`) are ignored. */
  apply(stage: StageName, state: 'start' | 'end' | 'skip') {
    const at = this.plan.indexOf(stage);
    if (at < 0) return;
    if (state === 'start') {
      // A later step started: earlier ones that never reported ran without events or were left out
      // (e.g. no Resolve export), and count as skipped.
      for (const earlier of this.plan.slice(0, at)) {
        const s = this.#states.get(earlier);
        if (s === undefined) this.#states.set(earlier, 'skipped');
        else if (s === 'current') this.#states.set(earlier, 'done');
      }
    }
    this.#states.set(stage, state === 'start' ? 'current' : state === 'end' ? 'done' : 'skipped');
  }

  get steps(): Step[] {
    return this.plan.map((stage) => ({ stage, state: this.#states.get(stage) ?? 'todo' }));
  }

  /** 1-based number of the step running now, or of the next one to come. */
  get position(): number {
    const steps = this.steps;
    const current = steps.findIndex((s) => s.state === 'current');
    if (current >= 0) return current + 1;
    const next = steps.findIndex((s) => s.state === 'todo');
    return next >= 0 ? next + 1 : steps.length;
  }
}
