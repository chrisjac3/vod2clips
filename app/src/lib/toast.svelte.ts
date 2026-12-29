// Short confirmations (#529): copied, saved, queued, exported, sent. Errors, warnings and anything
// that needs a decision stay next to their cause. Toasts.svelte draws them.

const MAX = 3;
const DURATION_MS = 4000;
/** Reading time for the longer ones. */
const MS_PER_CHAR = 60;

interface Toast {
  id: number;
  text: string;
}

let nextId = 0;
/** By toast id; nothing on screen depends on it. */
const timers: ReturnType<typeof setTimeout>[] = [];

class Toasts {
  list = $state<Toast[]>([]);
  #held = false;

  /** Shows `text`; the same text again only stays longer. */
  add(text: string) {
    let item = this.list.find((x) => x.text === text);
    if (!item) {
      item = { id: nextId++, text };
      this.list.push(item);
      if (this.list.length > MAX && this.list[0]) this.remove(this.list[0].id);
    }
    if (!this.#held) this.#start(item);
  }

  /** The pointer is over them: nothing goes away while it is read. */
  hold() {
    this.#held = true;
    for (const { id } of this.list) clearTimeout(timers[id]);
  }

  release() {
    this.#held = false;
    for (const item of this.list) this.#start(item);
  }

  remove(id: number) {
    clearTimeout(timers[id]);
    this.list = this.list.filter((x) => x.id !== id);
    if (!this.list.length) this.#held = false; // no more pointerleave once they are gone
  }

  /** What they said is no longer true, e.g. a queued job failed. */
  clear() {
    for (const { id } of this.list) this.remove(id);
  }

  #start({ id, text }: Toast) {
    clearTimeout(timers[id]);
    const wait = Math.max(DURATION_MS, text.length * MS_PER_CHAR);
    timers[id] = setTimeout(() => this.remove(id), wait);
  }
}

export const toasts = new Toasts();
export const toast = (text: string) => toasts.add(text);
