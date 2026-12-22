// Where a clip is posted (#326): how long it should be, and which part of the 1080×1920 frame the
// platform covers with its own buttons and text. The rendered video is the same for all of them.

import { H, W, type Box } from './layout';

/** Pixels of the frame to keep free at each edge. */
export type Margins = { top: number; right: number; bottom: number; left: number };
export type Platform = {
  /** The platform's own name, the same in every language. */
  name: string;
  /** Longest clip it takes or still recommends to others, in seconds. */
  max: number;
  margins: Margins;
};

/**
 * Reels: Meta's ads guide (14 % at the top, 35 % at the bottom, 6 % at the sides). YouTube and
 * TikTok only publish images of theirs; those numbers come from third-party guides. All of them are
 * a guide: the apps change, and a long caption covers more.
 */
export const PLATFORMS = {
  tiktok: {
    name: 'TikTok',
    max: 600,
    margins: { top: 108, right: 120, bottom: 320, left: 60 },
  },
  shorts: {
    name: 'YouTube Shorts',
    max: 180,
    margins: { top: 288, right: 192, bottom: 672, left: 48 },
  },
  reels: {
    name: 'Instagram Reels',
    max: 180, // longer ones are possible, but not shown to people who do not follow
    margins: { top: 269, right: 65, bottom: 672, left: 65 },
  },
} as const satisfies Record<string, Platform>;
export type PlatformId = keyof typeof PLATFORMS;
export const PLATFORM_IDS = Object.keys(PLATFORMS) as PlatformId[];

/** The part of the frame the platform leaves free. */
export function safeZone({ top, right, bottom, left }: Margins): Box {
  return [left, top, W - left - right, H - top - bottom];
}

const STORAGE_KEY = 'vod2clips.platform';

/** The platform chosen last, on this computer; none at first. */
export function storedPlatform(): PlatformId | '' {
  const saved = globalThis.localStorage?.getItem(STORAGE_KEY);
  return PLATFORM_IDS.find((id) => id === saved) ?? '';
}

export function storePlatform(id: PlatformId | '') {
  globalThis.localStorage?.setItem(STORAGE_KEY, id);
}
