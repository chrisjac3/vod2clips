/** Which keys are marked after a click (#329): plain click marks one, Ctrl/Cmd toggles, Shift adds
 * the range from the anchor (the last plainly or Ctrl-clicked card). */
export function select(
  keys: readonly string[],
  current: ReadonlySet<string>,
  anchor: string | null,
  key: string,
  mods: { toggle: boolean; range: boolean },
): { marked: Set<string>; anchor: string } {
  const from = anchor === null ? -1 : keys.indexOf(anchor);
  if (mods.range && anchor !== null && from >= 0) {
    const to = keys.indexOf(key);
    const range = keys.slice(Math.min(from, to), Math.max(from, to) + 1);
    return { marked: new Set(mods.toggle ? [...current, ...range] : range), anchor };
  }
  if (mods.toggle) {
    const marked = new Set(current);
    if (!marked.delete(key)) marked.add(key);
    return { marked, anchor: key };
  }
  return { marked: new Set([key]), anchor: key };
}
