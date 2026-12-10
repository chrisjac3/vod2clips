// The job queue as the whole app sees it: queue state, the running VOD's progress and status
// changes, fed by the backend's `jobs://…` events.
import {
  onCoreEvents,
  onJobsState,
  onVodChanges,
  vodsApi,
  type JobsSnapshot,
  type StageName,
  type VodChange,
} from '../api';

export type Progress = { vod: string; stage: StageName; pct: number | null };

class QueueStore {
  jobs = $state<JobsSnapshot>({ state: { state: 'idle' }, pending: [] });
  progress = $state<Progress | null>(null);
  /** The VOD list was fetched from Twitch in this session; later it updates from events. */
  refreshed = false;
  /** Titles of known VODs, for the status bar. */
  titles = $state<Record<string, string>>({});
  #changeListeners = new Set<(changes: VodChange[]) => void>();
  #started: Promise<void> | null = null;

  /** The VOD being processed (also while stopping). */
  get runningId(): string | null {
    const s = this.jobs.state;
    return s.state === 'running' || s.state === 'stopping' ? s.vod_id : null;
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
          if (!e.vod) continue;
          if (e.type === 'stage' && e.state === 'start') {
            this.progress = { vod: e.vod, stage: e.name, pct: null };
          } else if (e.type === 'progress') {
            this.progress = { vod: e.vod, stage: e.stage, pct: e.pct };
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
    return { title: this.titles[id] ?? id, pct: p?.pct ?? 0 };
  }

  /** Reset for tests. */
  reset() {
    this.jobs = { state: { state: 'idle' }, pending: [] };
    this.progress = null;
    this.titles = {};
    this.refreshed = false;
    this.#changeListeners.clear();
    this.#started = null;
  }
}

export const queue = new QueueStore();
