// The audio waveform on the timeline (#304): the proxy's sound decoded in the webview and reduced
// to peaks, kept in memory per file.

/** Peaks per second: enough for a frame-level zoom of a few minutes. */
export const PEAKS_PER_SECOND = 30;

export type Waveform = {
  /** Highest absolute sample per bucket, 0–1, scaled so the loudest bucket is 1. */
  peaks: Float32Array;
  /** VOD second of the first bucket. */
  start: number;
};

/** Highest absolute sample over all channels per `1 / perSecond` seconds, scaled to 0–1. */
export function peaks(
  channels: readonly Float32Array[],
  sampleRate: number,
  perSecond = PEAKS_PER_SECOND,
): Float32Array {
  const length = channels[0]?.length ?? 0;
  const size = Math.max(1, Math.round(sampleRate / perSecond));
  const out = new Float32Array(Math.ceil(length / size));
  for (const data of channels) {
    for (let i = 0; i < data.length; i++) {
      const v = Math.abs(data[i] ?? 0);
      const b = (i / size) | 0;
      if (v > (out[b] ?? 0)) out[b] = v;
    }
  }
  let top = 0;
  for (const v of out) top = Math.max(top, v);
  if (top > 0) for (let i = 0; i < out.length; i++) out[i] = (out[i] ?? 0) / top;
  return out;
}

/** An SVG path of the peaks from `from` to `to` (VOD seconds), x in seconds, y from 0 to 1. */
export function wavePath(wave: Waveform, from: number, to: number): string {
  const first = Math.max(0, Math.floor((from - wave.start) * PEAKS_PER_SECOND));
  const last = Math.min(wave.peaks.length, Math.ceil((to - wave.start) * PEAKS_PER_SECOND));
  let d = '';
  for (let i = first; i < last; i++) {
    const h = (wave.peaks[i] ?? 0) / 2;
    if (h < 0.01) continue;
    const x = (wave.start + (i + 0.5) / PEAKS_PER_SECOND).toFixed(3);
    d += `M${x} ${(0.5 - h).toFixed(3)}V${(0.5 + h).toFixed(3)}`;
  }
  return d;
}

const cache = new Map<string, Promise<Waveform | null>>();

/**
 * The waveform of the video at `src`, whose time 0 is VOD second `offset`; `null` if it has no
 * sound or cannot be decoded. Each file is decoded once.
 */
export function loadWaveform(src: string, offset: number): Promise<Waveform | null> {
  const key = `${src}@${offset}`;
  let p = cache.get(key);
  if (!p) {
    p = decode(src).then((data) => (data ? { peaks: data, start: offset } : null));
    cache.set(key, p);
  }
  return p;
}

async function decode(src: string): Promise<Float32Array | null> {
  if (typeof AudioContext === 'undefined') return null; // jsdom
  const ctx = new AudioContext();
  try {
    const bytes = await (await fetch(src)).arrayBuffer();
    const audio = await ctx.decodeAudioData(bytes);
    const channels = Array.from({ length: audio.numberOfChannels }, (_, i) =>
      audio.getChannelData(i),
    );
    return peaks(channels, audio.sampleRate);
  } catch {
    return null; // no waveform, the editor works without it
  } finally {
    void ctx.close();
  }
}
