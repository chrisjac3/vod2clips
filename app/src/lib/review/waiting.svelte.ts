// VODs whose clip selection waits for the review (#169), and how many clips they hold, for the
// review tab and the badge in the sidebar. Refreshed whenever a VOD changes its state.
import { reviewApi, vodsApi, type Vod } from '../api';
import { queue } from '../vods/queue.svelte';

class Waiting {
  vods = $state<Vod[]>([]);
  /** Clips per VOD id, discarded ones not counted. */
  clips = $state<Record<string, number>>({});
  loaded = $state(false);
  #stop: (() => void) | null = null;

  /** All clips waiting, for the badge. */
  get total(): number {
    return this.vods.reduce((n, v) => n + (this.clips[v.id] ?? 0), 0);
  }

  async refresh() {
    let vods: Vod[];
    try {
      vods = (await vodsApi.list()).vods.filter((v) => v.status === 'review');
    } catch {
      vods = []; // no channel yet: nothing can wait
    }
    const counts = await Promise.all(
      vods.map((v) =>
        reviewApi
          .load(v.id)
          .then((clips) => clips.filter((c) => !c.discarded).length)
          .catch(() => 0),
      ),
    );
    this.vods = vods;
    this.clips = Object.fromEntries(vods.map((v, i) => [v.id, counts[i] ?? 0]));
    this.loaded = true;
  }

  /** Keep the list current from now on. */
  start() {
    if (this.#stop) return;
    void this.refresh();
    this.#stop = queue.onChanges(() => void this.refresh());
  }

  /** For tests. */
  reset() {
    this.#stop?.();
    this.#stop = null;
    this.vods = [];
    this.clips = {};
    this.loaded = false;
  }
}

export const waiting = new Waiting();
