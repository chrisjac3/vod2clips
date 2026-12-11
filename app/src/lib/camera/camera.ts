// Camera settings of the pipeline (`camera.source`, `camera.corner`, #133).
import type { Config } from '../api';

export const CAMERA_SOURCES = ['none', 'facecam', 'vtuber'] as const;
export type CameraSource = (typeof CAMERA_SOURCES)[number];
export const CORNERS = ['top_left', 'top_right', 'bottom_left', 'bottom_right'] as const;
export type Corner = (typeof CORNERS)[number];
export type Camera = { source: CameraSource | ''; corner: Corner | '' };

export function cameraOf(config: Config): Camera {
  const c = (config.pipeline['camera'] ?? {}) as Partial<Camera>;
  return { source: c.source ?? '', corner: c.corner ?? '' };
}

/** A complete answer: no camera, or a camera with its corner. */
export function answered(c: Camera): boolean {
  return c.source === 'none' || (c.source !== '' && c.corner !== '');
}

export function withCamera(config: Config, c: Camera): void {
  const current = (config.pipeline['camera'] ?? {}) as Record<string, unknown>;
  config.pipeline['camera'] = {
    ...current,
    source: c.source,
    corner: c.source === 'none' ? '' : c.corner,
  };
}
