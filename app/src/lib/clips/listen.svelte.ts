// One player for listening to a music track or sound effect before choosing it (#223). Starting
// another file stops the one playing, so two never sound at once. The volume can change while it
// plays (#321).
import { convertFileSrc } from '@tauri-apps/api/core';

const clamp = (v: number) => Math.min(1, Math.max(0, v));

class Listen {
  /** The file playing now, or null. */
  playing = $state<string | null>(null);
  #audio: HTMLAudioElement | null = null;

  /** `volume` is 0–1. */
  toggle(path: string, volume = 1) {
    if (this.playing === path) {
      this.stop();
      return;
    }
    this.stop();
    const audio = new Audio(convertFileSrc(path));
    audio.volume = clamp(volume);
    audio.onended = () => {
      if (this.#audio === audio) this.stop();
    };
    this.#audio = audio;
    this.playing = path;
    try {
      void audio.play()?.catch(() => this.stop());
    } catch {
      this.stop(); // a file the webview cannot play
    }
  }

  /** Sets the volume of `path` if it is the file playing. */
  setVolume(path: string, volume: number) {
    if (this.#audio && this.playing === path) this.#audio.volume = clamp(volume);
  }

  stop() {
    this.#audio?.pause();
    this.#audio = null;
    this.playing = null;
  }
}

export const listen = new Listen();
