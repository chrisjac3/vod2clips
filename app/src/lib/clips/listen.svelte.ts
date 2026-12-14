// One player for listening to a music track or sound effect before choosing it (#223). Starting
// another file stops the one playing, so two never sound at once.
import { convertFileSrc } from '@tauri-apps/api/core';

class Listen {
  /** The file playing now, or null. */
  playing = $state<string | null>(null);
  #audio: HTMLAudioElement | null = null;

  toggle(path: string) {
    if (this.playing === path) {
      this.stop();
      return;
    }
    this.stop();
    const audio = new Audio(convertFileSrc(path));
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

  stop() {
    this.#audio?.pause();
    this.#audio = null;
    this.playing = null;
  }
}

export const listen = new Listen();
