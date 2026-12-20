// Thumbnails on the video track (#304): frames grabbed from a second, hidden video of the
// preview, only for the visible range, one at a time so scrubbing stays smooth. Kept per file.

/** Thumbnail height in CSS pixels: the video track's. */
export const THUMB_HEIGHT = 40;
/** Width of a 16:9 thumbnail. */
export const THUMB_WIDTH = Math.round((THUMB_HEIGHT * 16) / 9);

/** Steps between thumbnails, in seconds: shared by zoom levels so grabbed frames are reused. */
const STEPS = [0.1, 0.25, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300];

/** Seconds between thumbnails at `pxPerSecond`: at least one thumbnail wide. */
export function thumbStep(pxPerSecond: number): number {
  const need = THUMB_WIDTH / Math.max(pxPerSecond, 1e-6);
  return STEPS.find((s) => s >= need) ?? 600;
}

/** Thumbnail times on the `step` grid that touch `from`–`to`. */
export function thumbTimes(from: number, to: number, step: number): number[] {
  const first = Math.floor(from / step);
  const last = Math.ceil(to / step);
  return Array.from({ length: Math.max(0, last - first) }, (_, i) =>
    Number(((first + i) * step).toFixed(3)),
  );
}

/** What the maker needs of an `HTMLVideoElement`. */
export interface SeekableVideo {
  currentTime: number;
  /** At least 1 (HAVE_METADATA) before a seek fires `seeked`. */
  readyState: number;
  addEventListener(
    type: 'seeked' | 'error' | 'loadedmetadata',
    fn: () => void,
    opts?: { once?: boolean },
  ): void;
}

/**
 * Grabs frames of one video, the latest request first. `grab` turns the video at the current
 * frame into an image; `done` is called with each new thumbnail.
 */
export class ThumbMaker<V extends SeekableVideo, T> {
  readonly #made = new Map<number, T>();
  #wanted: number[] = [];
  #busy = false;

  constructor(
    private readonly video: V,
    /** The VOD second at the video's time 0. */
    private readonly offset: number,
    private readonly grab: (video: V) => T | null,
    private readonly done: (at: number, image: T) => void,
  ) {}

  /** The thumbnail at VOD second `at`, if made. */
  get(at: number): T | undefined {
    return this.#made.get(at);
  }

  /** Makes the thumbnails at these VOD seconds; replaces what was asked for before. */
  want(times: readonly number[]): void {
    this.#wanted = times.filter((t) => !this.#made.has(t));
    void this.#next();
  }

  async #next(): Promise<void> {
    if (this.#busy) return;
    this.#busy = true;
    try {
      for (let at = this.#wanted.shift(); at !== undefined; at = this.#wanted.shift()) {
        if (this.#made.has(at)) continue;
        if (!(await this.#seek(at - this.offset))) continue;
        const image = this.grab(this.video);
        if (!image) continue;
        this.#made.set(at, image);
        this.done(at, image);
      }
    } finally {
      this.#busy = false;
    }
  }

  async #seek(time: number): Promise<boolean> {
    if (time < 0) return false;
    // Before its metadata a video takes the time as its start and fires no `seeked`
    if (this.video.readyState < 1 && !(await this.#once('loadedmetadata'))) return false;
    const seeked = this.#once('seeked');
    this.video.currentTime = time;
    return seeked;
  }

  /** Whether `type` came before an error. */
  #once(type: 'seeked' | 'loadedmetadata'): Promise<boolean> {
    return new Promise((resolve) => {
      this.video.addEventListener(type, () => resolve(true), { once: true });
      this.video.addEventListener('error', () => resolve(false), { once: true });
    });
  }
}

/**
 * The video's current frame on a small canvas; `null` without a frame. A canvas and not an image
 * URL: the preview comes from the asset protocol, another origin, so its pixels cannot be read.
 */
export function grabFrame(video: HTMLVideoElement): HTMLCanvasElement | null {
  if (!video.videoWidth) return null;
  const canvas = document.createElement('canvas');
  canvas.width = THUMB_WIDTH * 2; // sharp on high-density screens
  canvas.height = THUMB_HEIGHT * 2;
  const ctx = canvas.getContext('2d');
  if (!ctx) return null;
  ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
  return canvas;
}
