import { describe, expect, it } from 'vitest';

import { PiecePlayer, type VideoLike } from './playback';
import { duration, pieceAt, pieces, toOutput, toVod } from './time';

describe('pieces', () => {
  it('leaves what the cuts do not take, in time order', () => {
    expect(
      pieces(10, 40, [
        [30, 32],
        [15, 20],
      ]),
    ).toEqual([
      [10, 15],
      [20, 30],
      [32, 40],
    ]);
  });

  it('drops cuts outside the clip and pieces shorter than a frame', () => {
    expect(
      pieces(10, 20, [
        [0, 5],
        [10, 12],
        [12.01, 15],
        [25, 30],
      ]),
    ).toEqual([[15, 20]]);
    expect(pieces(10, 20, [[5, 25]])).toEqual([]);
  });

  it('joins overlapping cuts', () => {
    expect(
      pieces(0, 10, [
        [2, 5],
        [4, 6],
      ]),
    ).toEqual([
      [0, 2],
      [6, 10],
    ]);
  });
});

describe('time mapping', () => {
  const kept = pieces(10, 40, [
    [15, 20],
    [30, 32],
  ]);

  it('maps VOD time to output time, a cut to its edge', () => {
    expect(duration(kept)).toBe(23);
    expect(toOutput(kept, 5)).toBe(0);
    expect(toOutput(kept, 12)).toBe(2);
    expect(toOutput(kept, 14.999)).toBeCloseTo(4.999);
    expect(toOutput(kept, 15)).toBe(5);
    expect(toOutput(kept, 17)).toBe(5);
    expect(toOutput(kept, 20)).toBe(5);
    expect(toOutput(kept, 21)).toBe(6);
    expect(toOutput(kept, 40)).toBe(23);
    expect(toOutput(kept, 50)).toBe(23);
  });

  it('maps output time back, a piece edge to the next piece', () => {
    expect(toVod(kept, 0)).toBe(10);
    expect(toVod(kept, 4.5)).toBe(14.5);
    expect(toVod(kept, 5)).toBe(20);
    expect(toVod(kept, 15)).toBe(32);
    expect(toVod(kept, 99)).toBe(40);
    expect(toVod([], 3)).toBe(0);
    for (const out of [0, 1, 4.9, 5, 7.5, 14.9, 15, 22.9]) {
      expect(toOutput(kept, toVod(kept, out))).toBeCloseTo(out);
    }
  });

  it('finds the piece at a time or the next one', () => {
    expect(pieceAt(kept, 9)).toBe(0);
    expect(pieceAt(kept, 17)).toBe(1);
    expect(pieceAt(kept, 30)).toBe(2);
    expect(pieceAt(kept, 40)).toBe(-1);
  });
});

class FakeVideo implements VideoLike {
  currentTime = 0;
  paused = true;
  ended = false;
  play() {
    this.paused = false;
    return Promise.resolve();
  }
  pause() {
    this.paused = true;
  }
}

describe('PiecePlayer', () => {
  // The file starts at VOD second 100.
  const kept = pieces(110, 140, [
    [115, 120],
    [130, 132],
  ]);

  it('switches to the waiting video at each cut, sought ahead of time', async () => {
    const [a, b] = [new FakeVideo(), new FakeVideo()];
    const player = new PiecePlayer([a, b], 100, kept);
    expect(await player.start(110)).toBe(110);
    expect([a.currentTime, a.paused]).toEqual([10, false]);
    expect(b.currentTime).toBe(20); // waits at the next piece

    a.currentTime = 14.9;
    expect(player.step()).toBeCloseTo(114.9);
    expect(player.video).toBe(a);

    a.currentTime = 15.01; // the first piece is over
    expect(player.step()).toBe(120);
    expect(player.video).toBe(b);
    expect([a.paused, b.paused]).toEqual([true, false]);
    expect(a.currentTime).toBe(32); // now waits at the third piece

    b.currentTime = 30;
    expect(player.step()).toBe(132);
    expect(player.video).toBe(a);

    a.currentTime = 40;
    expect(player.step()).toBeNull();
    expect([a.paused, b.paused]).toEqual([true, true]);
  });

  it('is over when the file ends just before the clip does', async () => {
    const a = new FakeVideo();
    const player = new PiecePlayer([a, new FakeVideo()], 0, [[0, 6.17]]);
    await player.start(0);
    a.currentTime = 6.166;
    expect(player.step()).toBe(6.166);
    a.ended = true;
    expect(player.step()).toBeNull();
    expect(a.paused).toBe(true);
  });

  it('never reports a time inside a cut', async () => {
    const [a, b] = [new FakeVideo(), new FakeVideo()];
    const player = new PiecePlayer([a, b], 100, kept);
    await player.start(110);
    for (let t = 10; t <= 40; t += 0.25) {
      player.video.currentTime = Math.max(player.video.currentTime, t);
      const at = player.step();
      if (at === null) break;
      expect(kept.some(([x, y]) => at >= x && at < y)).toBe(true);
    }
  });

  it('starts inside a cut at the next piece, and not past the end', async () => {
    const player = new PiecePlayer([new FakeVideo(), new FakeVideo()], 100, kept);
    expect(await player.start(117)).toBe(120);
    expect(player.video.currentTime).toBe(20);
    expect(await player.start(140)).toBeNull();
  });
});
