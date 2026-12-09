// First-run wizard state. The current step survives a restart so the wizard can be resumed.
// Import comes early: an imported installation brings its channel and settings along.
export const STEPS = [
  'system',
  'import',
  'runtime',
  'tools',
  'twitch',
  'claude',
  'output',
] as const;
export type Step = (typeof STEPS)[number];
export type StepState = 'open' | 'done' | 'skipped';

const STORAGE_KEY = 'vod2clips.wizard';

type Saved = { step: Step; states: Partial<Record<Step, StepState>>; finished: boolean };

function load(): Saved {
  try {
    const raw = JSON.parse(globalThis.localStorage?.getItem(STORAGE_KEY) ?? 'null') as Saved | null;
    if (raw && STEPS.includes(raw.step)) return raw;
  } catch {
    // A broken entry starts the wizard over.
  }
  return { step: 'system', states: {}, finished: false };
}

let saved = $state<Saved>(load());

function persist() {
  globalThis.localStorage?.setItem(STORAGE_KEY, JSON.stringify(saved));
}

export const wizard = {
  get step(): Step {
    return saved.step;
  },
  get index(): number {
    return STEPS.indexOf(saved.step);
  },
  get finished(): boolean {
    return saved.finished;
  },
  state(step: Step): StepState {
    return saved.states[step] ?? 'open';
  },
  go(step: Step) {
    saved.step = step;
    persist();
  },
  /** Mark the current step and move on; after the last step the wizard is finished. */
  complete(how: 'done' | 'skipped') {
    saved.states[saved.step] = how;
    const next = STEPS[this.index + 1];
    if (next) saved.step = next;
    else saved.finished = true;
    persist();
  },
  back() {
    const prev = STEPS[this.index - 1];
    if (prev) this.go(prev);
  },
  /** Leave the wizard without finishing it ("set up later"). */
  dismiss() {
    saved.finished = true;
    persist();
  },
  /** Run the wizard again (from the settings view). */
  restart() {
    saved = { step: 'system', states: {}, finished: false };
    persist();
  },
};
