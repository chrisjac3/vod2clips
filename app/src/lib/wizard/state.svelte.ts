// First-run wizard state. The current step survives a restart so the wizard can be resumed. It is
// kept in the WebView's local storage, which can get lost; that the setup is done is also in the
// settings file (#504).
import { setupApi } from '../api';

export const STEPS = [
  'system',
  'runtime',
  'tools',
  'twitch',
  'claude',
  'camera',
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
/** Whether to show the wizard is known: not before the settings were read, unless it is finished. */
let checked = $state(false);

function persist() {
  globalThis.localStorage?.setItem(STORAGE_KEY, JSON.stringify(saved));
}

function finish() {
  saved.finished = true;
  persist();
  // Only for the next start: the app works without it
  setupApi.setupFinish().catch(() => undefined);
}

export const wizard = {
  get checked(): boolean {
    return checked || saved.finished;
  },
  /** At app start: an app that is set up does not start in the wizard. */
  async check() {
    if (!saved.finished) {
      // Settings from before `setup_done`: they have a channel, but local storage was lost
      const lost = !globalThis.localStorage?.getItem(STORAGE_KEY);
      const now = await setupApi.settingsLoad().catch(() => null);
      const app = now?.config.app;
      if (app?.setup_done || (lost && now?.exists && now.config.pipeline.channel.trim())) finish();
    } else finish();
    checked = true;
  },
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
    if (next) {
      saved.step = next;
      persist();
    } else finish();
  },
  back() {
    const prev = STEPS[this.index - 1];
    if (prev) this.go(prev);
  },
  /** Leave the wizard without finishing it ("set up later"). */
  dismiss() {
    finish();
  },
  /** Run the wizard again (from the settings view). */
  restart() {
    saved = { step: 'system', states: {}, finished: false };
    checked = true;
    persist();
  },
};
