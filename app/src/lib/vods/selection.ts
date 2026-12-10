// Multi-select for lists: click toggles, Shift extends from the last clicked item.

export class Selection {
  ids = new Set<string>();
  anchor: string | null = null;

  /** Toggle `id`; with `range`, set everything between the anchor and `id` to the new state. */
  toggle(order: readonly string[], id: string, range = false): Set<string> {
    const on = !this.ids.has(id);
    const next = new Set(this.ids);
    const from = this.anchor === null ? -1 : order.indexOf(this.anchor);
    const to = order.indexOf(id);
    if (range && from >= 0 && to >= 0) {
      const [a, b] = from < to ? [from, to] : [to, from];
      for (const other of order.slice(a, b + 1)) {
        if (on) next.add(other);
        else next.delete(other);
      }
    } else if (on) {
      next.add(id);
    } else {
      next.delete(id);
    }
    this.anchor = id;
    this.ids = next;
    return next;
  }

  /** Select all of `order`, or none if all are selected already. */
  toggleAll(order: readonly string[]): Set<string> {
    const all = order.length > 0 && order.every((id) => this.ids.has(id));
    this.ids = all ? new Set() : new Set(order);
    return this.ids;
  }

  /** Drop ids that are no longer listed. */
  keep(order: readonly string[]): Set<string> {
    const listed = new Set(order);
    this.ids = new Set([...this.ids].filter((id) => listed.has(id)));
    if (this.anchor !== null && !listed.has(this.anchor)) this.anchor = null;
    return this.ids;
  }
}
