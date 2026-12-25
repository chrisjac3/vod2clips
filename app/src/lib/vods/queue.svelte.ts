// The job queue as the whole app sees it: queue state, the running VOD's progress and status
// changes, fed by the backend's `jobs://…` events.
import {
  eventJobId,
  onCoreEvents,
  onJobsState,
  onVodChanges,
  vodsApi,
  type JobsSnapshot,
  type StageName,
  type Vod,
  type VodChange,
} from '../api';
import { RunSteps, type Step } from './steps';

export type Progress = {
  /** The VOD id or `clip:<slug>`. */
  vod: string;
  stage: StageName;
  pct: number | null;
  eta_s?: number | null | undefined;
  speed?: number | null | undefined;
  unit?: string | null | undefined;
};

class QueueStore {
  #jobs = $state<JobsSnapshot>({ state: { state: 'idle' }, pending: [] });

  get jobs(): JobsSnapshot {
    return this.#jobs;
  }

  /** Also set by views with the answer of a queue command. */
  set jobs(next: JobsSnapshot) {
    this.#jobs = next;
    this.#followRun();
  }
  progress = $state<Progress | null>(null);
  /** The VOD list was fetched from Twitch in this session; later it updates from events. */
  refreshed = false;
  /** VODs of a stream that is still running (from the last refresh); never queued. */
  live = $state<string[]>([]);
  /** Titles of known VODs and Twitch clips (`clip:<slug>`), for the status bar. */
  titles = $state<Record<string, string>>({});
  /** The running job's steps (#171): done, skipped, current, still to come. */
  steps = $state<Step[]>([]);
  /** 1-based number of the current step in {@link steps}. */
  stepPosition = $state(0);
  #run: RunSteps | null = null;
  #changeListeners = new Set<(changes: VodChange[]) => void>();
  #started: Promise<void> | null = null;

  /** The VOD being processed (also while stopping). */
  get runningId(): string | null {
    const s = this.jobs.state;
    return s.state === 'running' || s.state === 'stopping' ? s.vod_id : null;
  }

  /** Start following the steps of a newly running job; keep them while it runs. */
  #followRun() {
    const s = this.jobs.state;
    const id = this.runningId;
    if (!id) {
      if (this.#run) {
        this.#run = null;
        this.#publishSteps();
      }
      return;
    }
    if (this.#run?.jobId === id) return;
    const selectOnly = (s.state === 'running' || s.state === 'stopping') && !!s.select_only;
    this.#run = new RunSteps(id, selectOnly);
    this.#publishSteps();
    // A VOD the daily check found while the app was open: no view has shown its title yet.
    // Twitch clips and own videos (`clip:…`, `file:…`) are not in the list of VODs.
    if (!this.titles[id] && !id.includes(':')) {
      vodsApi
        .list()
        .then((list) => this.learnTitles(list.vods))
        .catch(() => undefined); // the id is shown instead
    }
  }

  /** Remember the titles of these VODs for the status bar and the notifications. */
  learnTitles(vods: readonly Vod[]) {
    this.titles = { ...this.titles, ...Object.fromEntries(vods.map((v) => [v.id, v.title])) };
  }

  #stage(id: string, name: StageName, state: 'start' | 'end' | 'skip') {
    if (this.#run?.jobId !== id) {
      const s = this.jobs.state;
      const selectOnly =
        (s.state === 'running' || s.state === 'stopping') && s.vod_id === id && !!s.select_only;
      this.#run = new RunSteps(id, selectOnly);
    }
    this.#run.apply(name, state);
    this.#publishSteps();
  }

  #publishSteps() {
    this.steps = this.#run?.steps ?? [];
    this.stepPosition = this.#run?.position ?? 0;
  }

  /** Subscribe to the backend once; later calls return the same promise. */
  start(): Promise<void> {
    this.#started ??= this.#subscribe();
    return this.#started;
  }

  async #subscribe() {
    await Promise.all([
      onJobsState((s) => (this.jobs = s)),
      onVodChanges((changes) => {
        for (const c of changes) {
          if (c.status !== 'running' && this.progress?.vod === c.vod_id) this.progress = null;
        }
        for (const listener of this.#changeListeners) listener(changes);
      }),
      onCoreEvents((batch) => {
        for (const e of batch) {
          const id = eventJobId(e);
          if (!id) continue;
          if (e.type === 'stage') this.#stage(id, e.name, e.state);
          if (e.type === 'stage' && e.state === 'start') {
            this.progress = { vod: id, stage: e.name, pct: null };
          } else if (e.type === 'progress') {
            this.progress = {
              vod: id,
              stage: e.stage,
              pct: e.pct,
              eta_s: e.eta_s,
              speed: e.speed,
              unit: e.unit,
            };
          }
        }
      }),
    ]);
    try {
      this.jobs = await vodsApi.jobsState();
    } catch {
      // No backend yet (e.g. first start); the state arrives with the next event.
    }
  }

  /** Called with every batch of VOD status changes; returns the unsubscribe function. */
  onChanges(listener: (changes: VodChange[]) => void): () => void {
    this.#changeListeners.add(listener);
    return () => this.#changeListeners.delete(listener);
  }

  /** What the status bar shows while a VOD is processed. */
  get statusJob(): { title: string; pct: number } | null {
    const id = this.runningId;
    if (!id) return null;
    const p = this.progress?.vod === id ? this.progress : null;
    return { title: this.titles[id] || id, pct: p?.pct ?? 0 };
  }

  /** Open and failed VODs, oldest first (like `--all`), without VODs of a running stream. */
  processable(vods: readonly Vod[]): string[] {
    return vods
      .filter((v) => (v.status === 'open' || v.status === 'error') && !this.live.includes(v.id))
      .map((v) => v.id)
      .reverse();
  }

  /** Queue every processable VOD; returns how many. */
  async processOpen(vods: readonly Vod[]): Promise<number> {
    const ids = this.processable(vods);
    this.jobs = await vodsApi.enqueue(ids, false);
    return ids.length;
  }

  /** Reset for tests. */
  reset() {
    this.jobs = { state: { state: 'idle' }, pending: [] };
    this.progress = null;
    this.#run = null;
    this.steps = [];
    this.stepPosition = 0;
    this.titles = {};
    this.refreshed = false;
    this.live = [];
    this.#changeListeners.clear();
    this.#started = null;
  }
}

export const queue = new QueueStore();
