// Which "What's new?" entries the user has not opened yet (#285).
import type { Entry } from './entries';

const STORAGE_KEY = 'vod2clips.whats_new_seen';

/** Orders `1.2.3-beta.4` style versions; a release sorts after its pre-releases. */
export function compareVersions(a: string, b: string): number {
  const [coreA = '', preA] = a.split('-', 2);
  const [coreB = '', preB] = b.split('-', 2);
  const byParts = (x: string[], y: string[]) => {
    for (let i = 0; i < Math.max(x.length, y.length); i++) {
      const [p, q] = [x[i], y[i]];
      if (p === undefined || q === undefined) return p === undefined ? -1 : 1;
      const [m, n] = [Number(p), Number(q)];
      const diff = Number.isInteger(m) && Number.isInteger(n) ? m - n : p < q ? -1 : p > q ? 1 : 0;
      if (diff !== 0) return Math.sign(diff);
    }
    return 0;
  };
  const core = byParts(coreA.split('.'), coreB.split('.'));
  if (core !== 0 || preA === preB) return core;
  if (preA === undefined) return 1;
  if (preB === undefined) return -1;
  return byParts(preA.split('.'), preB.split('.'));
}

/**
 * Entries newer than `seen` up to `current`, newest first. Without `seen` (a setup from before this
 * feature) only the current version's entry counts.
 */
export function pending(entries: Entry[], current: string, seen: string | null): Entry[] {
  return entries
    .filter((e) =>
      seen === null
        ? e.version === current
        : compareVersions(e.version, seen) > 0 && compareVersions(e.version, current) <= 0,
    )
    .sort((a, b) => compareVersions(b.version, a.version));
}

/** The last version whose news the user opened; `null` is a setup from before this feature. */
export function loadSeen(): string | null {
  return globalThis.localStorage?.getItem(STORAGE_KEY) ?? null;
}

export function saveSeen(): string {
  globalThis.localStorage?.setItem(STORAGE_KEY, __APP_VERSION__);
  return __APP_VERSION__;
}

/**
 * A fresh install has nothing new to tell. Called at app start, while the setup is still open: the
 * sidebar with the button only appears once it is finished.
 */
export function skipOnFreshInstall(setupFinished: boolean) {
  if (!setupFinished && loadSeen() === null) saveSeen();
}
