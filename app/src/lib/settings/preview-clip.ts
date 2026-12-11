// The clip whose frame the subtitle and hook previews draw on (#165). The frame comes from the
// video of the clip's Resolve package: the same picture as the clip, without hook and subtitles.
import type { ClipItem } from '../api';

/** `app.preview_clip` for the plain background. */
export const NO_CLIP = 'none';
/** Twice the previews' 216 px, sharp on high-density screens. */
export const FRAME_WIDTH = 432;

export const clipKey = (c: ClipItem) => `${c.vod_id}/${c.index}`;

/** Clips with a frame to show, newest first. */
export function frameClips(clips: ClipItem[]): ClipItem[] {
  return clips.filter((c) => c.resolve_dir).sort((a, b) => b.created_at - a.created_at);
}

/** The clip for a setting: the chosen one, else the newest; none for `none` or without clips. */
export function previewClip(clips: ClipItem[], choice: string | undefined): ClipItem | null {
  if (choice === NO_CLIP) return null;
  return clips.find((c) => clipKey(c) === choice) ?? clips[0] ?? null;
}

/** The video in the clip's Resolve package, with the folder's own separator. */
export function framePath(clip: ClipItem): string | null {
  const dir = clip.resolve_dir;
  if (!dir) return null;
  const sep = dir.includes('\\') && !dir.includes('/') ? '\\' : '/';
  return `${dir.replace(/[\\/]+$/, '')}${sep}video.mp4`;
}
