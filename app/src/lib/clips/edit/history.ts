// Undo and redo for the clip editor (#296): snapshots of the whole edit, which is small.

export class EditHistory<T> {
  #past: string[] = [];
  #future: string[] = [];
  #present: string;
  /** The group of the last step; a record in the same group joins that step. */
  #group: string | undefined;

  constructor(
    initial: T,
    private readonly limit = 200,
  ) {
    this.#present = JSON.stringify(initial);
  }

  get canUndo(): boolean {
    return this.#past.length > 0;
  }

  get canRedo(): boolean {
    return this.#future.length > 0;
  }

  /** Starts again from `state`, without steps to undo or redo. */
  reset(state: T): void {
    this.#past = [];
    this.#future = [];
    this.#present = JSON.stringify(state);
    this.#group = undefined;
  }

  /**
   * Records `state` as a new step, or as part of the last step when it has the same `group` (a
   * drag, or typing in one field). Returns false when nothing changed.
   */
  record(state: T, group?: string): boolean {
    const next = JSON.stringify(state);
    if (next === this.#present) return false;
    if (group === undefined || group !== this.#group) {
      this.#past.push(this.#present);
      if (this.#past.length > this.limit) this.#past.shift();
    }
    this.#present = next;
    this.#future = [];
    this.#group = group;
    return true;
  }

  /** The state before the last step, or null when there is none. */
  undo(): T | null {
    const prev = this.#past.pop();
    if (prev === undefined) return null;
    this.#future.push(this.#present);
    return this.#move(prev);
  }

  /** The state of the last step undone, or null when there is none. */
  redo(): T | null {
    const next = this.#future.pop();
    if (next === undefined) return null;
    this.#past.push(this.#present);
    return this.#move(next);
  }

  #move(to: string): T {
    this.#present = to;
    this.#group = undefined;
    return JSON.parse(to) as T;
  }
}
