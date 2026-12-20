import { describe, expect, it } from 'vitest';

import { THUMB_WIDTH, ThumbMaker, thumbStep, thumbTimes, type SeekableVideo } from './thumbs';

/** A video that finishes each seek when told to. */
class FakeVideo implements SeekableVideo {
  seeks: number[] = [];
  readyState = 1;
  #seeked: (() => void)[] = [];
  #loaded: (() => void)[] = [];
  #time = 0;
  get currentTime() {
    return this.#time;
  }
  set currentTime(t: number) {
    this.#time = t;
    this.seeks.push(t);
  }
  addEventListener(type: 'seeked' | 'error' | 'loadedmetadata', fn: () => void) {
    if (type === 'seeked') this.#seeked.push(fn);
    if (type === 'loadedmetadata') this.#loaded.push(fn);
  }
  /** The metadata arrives. */
  async load() {
    this.readyState = 1;
    for (const fn of this.#loaded.splice(0)) fn();
    await Promise.resolve();
    await Promise.resolve();
  }
  /** Finishes the pending seek. */
  async finish() {
    this.#seeked.shift()?.();
    await Promise.resolve();
    await Promise.resolve();
  }
}

describe('thumbnails', () => {
  it('spaces thumbnails at least one wide, on shared steps', () => {
    expect(thumbStep(THUMB_WIDTH)).toBe(1);
    expect(thumbStep(THUMB_WIDTH * 4)).toBe(0.25);
    expect(thumbStep(1)).toBe(120);
    expect(thumbStep(0)).toBe(600);
  });

  it('lists the times that touch the range', () => {
    expect(thumbTimes(3, 12, 5)).toEqual([0, 5, 10]);
    expect(thumbTimes(1.05, 1.3, 0.1)).toEqual([1, 1.1, 1.2]);
    expect(thumbTimes(5, 5, 1)).toEqual([]);
  });

  it('grabs one frame at a time, the latest request first, each once', async () => {
    const video = new FakeVideo();
    const made: [number, string][] = [];
    const maker = new ThumbMaker(
      video,
      100,
      (v) => `frame@${v.currentTime}`,
      (at, url) => made.push([at, url]),
    );
    maker.want([100, 101, 102]);
    expect(video.seeks).toEqual([0]); // one seek at a time
    await video.finish();
    expect(made).toEqual([[100, 'frame@0']]);
    // The view moved: 102 is no longer wanted, 100 is made already
    maker.want([100, 105]);
    await video.finish(); // 101, asked for before the move, was on its way
    await video.finish();
    expect(video.seeks).toEqual([0, 1, 5]);
    expect(made.map(([at]) => at)).toEqual([100, 101, 105]);
    expect(maker.get(105)).toBe('frame@5');
    // Before the video's start: skipped
    maker.want([99]);
    expect(video.seeks).toHaveLength(3);
  });

  it('waits for the metadata before the first seek', async () => {
    const video = new FakeVideo();
    video.readyState = 0;
    const made: number[] = [];
    const maker = new ThumbMaker(
      video,
      0,
      () => 'frame',
      (at) => made.push(at),
    );
    maker.want([2]);
    await Promise.resolve();
    expect(video.seeks).toEqual([]);
    await video.load();
    expect(video.seeks).toEqual([2]);
    await video.finish();
    expect(made).toEqual([2]);
  });
});
