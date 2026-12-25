// Gapless playback over cuts (#300): two video elements with the same source take turns. The one
// on screen plays the current piece; the other waits at the start of the next piece, already
// sought, and takes over the moment the current piece ends. Only the video on screen is drawn, so
// no frame from a cut-out range is ever shown.

import { pieceAt, type Piece } from './time';

/** What the player needs of an `HTMLVideoElement`. */
export interface VideoLike {
  currentTime: number;
  readonly ended: boolean;
  play(): Promise<void>;
  pause(): void;
}

export class PiecePlayer<V extends VideoLike> {
  #shown = 0;
  #piece = 0;

  /**
   * @param videos Two videos of the same file.
   * @param offset The VOD second at the file's time 0.
   * @param kept The pieces to play, in time order.
   */
  constructor(
    private readonly videos: readonly [V, V],
    private readonly offset: number,
    private readonly kept: readonly Piece[],
  ) {}

  /** The video on screen. */
  get video(): V {
    return this.#shown === 0 ? this.videos[0] : this.videos[1];
  }

  get #waiting(): V {
    return this.#shown === 0 ? this.videos[1] : this.videos[0];
  }

  /**
   * Starts playing at VOD second `at` (inside a cut: at the next piece). Returns the VOD second
   * it starts at, or `null` if nothing is left to play.
   */
  async start(at: number): Promise<number | null> {
    const i = pieceAt(this.kept, at);
    const piece = this.kept[i];
    if (!piece) return null;
    this.#piece = i;
    const from = Math.max(at, piece[0]);
    this.video.currentTime = from - this.offset;
    this.#prepare();
    await this.video.play();
    return from;
  }

  /**
   * The VOD second on screen now; switches to the waiting video when the current piece is over.
   * `null` once the last piece is over (playback is then paused).
   */
  step(): number | null {
    const at = this.offset + this.video.currentTime;
    const [, end] = this.kept[this.#piece] ?? [0, 0];
    // The file can be some milliseconds shorter than the clip: its times are rounded
    if (at < end && !this.video.ended) return at;
    const next = this.kept[this.#piece + 1];
    if (!next) {
      this.pause();
      return null;
    }
    const done = this.video;
    this.#piece += 1;
    this.#shown = 1 - this.#shown;
    void this.video.play().catch(() => {}); // a failed start shows as a stalled picture
    done.pause();
    this.#prepare();
    return next[0];
  }

  pause(): void {
    for (const v of this.videos) v.pause();
  }

  /** Seeks the waiting video to the start of the piece after the current one. */
  #prepare(): void {
    const next = this.kept[this.#piece + 1];
    if (next) this.#waiting.currentTime = next[0] - this.offset;
  }
}
