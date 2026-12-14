// The settings page: every key of the settings document, grouped, with its input type and
// limits. Labels and explanations come from i18n (`settings.<path>` and `settings.<path>.help`).

export type FieldType =
  | { type: 'text' }
  | { type: 'int'; min?: number; max?: number; unit?: string }
  | { type: 'float'; min: number; max: number; step: number; unit?: string }
  | { type: 'bool' }
  | {
      type: 'select';
      options: readonly string[];
      /** Marked as recommended in the list. */
      recommended?: string;
      /** i18n prefix of a description per option, shown under the list (`<about>.<option>`). */
      about?: string;
    }
  | { type: 'list' }
  | { type: 'color' }
  | { type: 'folder' }
  /** `HH:MM` (24 h). */
  | { type: 'time' }
  /** A font family from the assets or the installed fonts (#162); `auto`: empty is allowed. */
  | { type: 'font'; auto?: boolean };

export type Field = { path: string } & FieldType;
export type Group = { id: string; fields: Field[] };

const QUALITIES = [
  '1080p60',
  '1080p30',
  '1080p',
  '936p60',
  '720p60',
  '720p30',
  '720p',
  '480p',
  '360p',
  '160p',
  'audio',
] as const;

const p = (path: string, type: FieldType): Field => ({ path: `pipeline.${path}`, ...type });
const int = (min?: number, max?: number, unit?: string): FieldType => ({
  type: 'int',
  ...(min === undefined ? {} : { min }),
  ...(max === undefined ? {} : { max }),
  ...(unit === undefined ? {} : { unit }),
});
const float = (min: number, max: number, step: number): FieldType => ({
  type: 'float',
  min,
  max,
  step,
});
const text: FieldType = { type: 'text' };
const bool: FieldType = { type: 'bool' };
const list: FieldType = { type: 'list' };
const color: FieldType = { type: 'color' };
const select = (...options: string[]): FieldType => ({ type: 'select', options });

/** faster-whisper models worth offering, most accurate first (#163). */
export const WHISPER_MODELS = ['large-v3', 'large-v3-turbo', 'medium', 'small', 'base'] as const;
const whisper = (recommended: string): FieldType => ({
  type: 'select',
  options: WHISPER_MODELS,
  recommended,
  about: 'settings.whisper',
});

export const GROUPS: Group[] = [
  {
    id: 'channel',
    fields: [
      p('channel', text),
      p('prompt.channel_name', text),
      p('prompt.title_examples', list),
      p('prompt.chat_hints', list),
      p('max_vods_per_run', int(1)),
      p('look_back_vods', int(1)),
      p('download_audio_only', bool),
      p('quality', { type: 'select', options: QUALITIES }),
      p('download_threads', int(1, 32)),
      p('keep_vod', bool),
    ],
  },
  {
    id: 'clips',
    fields: [
      p('clips_per_vod', int(1)),
      p('clips_max_per_vod', int(1)),
      p('clip_min_seconds', int(1, undefined, 's')),
      p('clip_max_seconds', int(2, undefined, 's')),
      p('cuts.enabled', bool),
      p('cuts.min_pause_seconds', float(0.3, 5, 0.1)),
      p('cuts.padding_seconds', float(0, 1, 0.05)),
      p('triggers.enabled', bool),
      p('triggers.phrases', list),
      p('triggers.lead_seconds', int(5, 120, 's')),
      p('candidate_count', int(1)),
      p('candidate_window_seconds', int(10, undefined, 's')),
      p('chat_reactions', list),
    ],
  },
  {
    id: 'transcription',
    fields: [
      p('transcribe_mode', select('auto', 'full', 'candidates')),
      p('whisper_model', whisper('large-v3-turbo')),
      p('whisper_model_cpu', whisper('small')),
      p('whisper_device', select('auto', 'cuda', 'cpu')),
      p('language', text),
      p('transcribe.hotwords', list),
      p('transcribe.replacements', list),
      p('transcribe.second_pass', bool),
    ],
  },
  {
    id: 'claude',
    fields: [
      p('ai.provider', select('claude', 'codex', 'local')),
      p('claude_model', select('sonnet', 'opus', 'haiku')),
      p('ai.codex_model', text),
      p('ai.local_url', text),
      p('ai.local_model', text),
      p('claude_timeout_seconds', int(30, undefined, 's')),
      { path: 'app.show_usage', type: 'bool' },
    ],
  },
  {
    id: 'layout',
    fields: [
      p('layout', select('auto', 'split', 'blur', 'crop')),
      p('blur_fg_zoom', float(1, 3, 0.05)),
      p('crop_center_x', float(0, 1, 0.01)),
      p('facecam.x', int(0, undefined, 'px')),
      p('facecam.y', int(0, undefined, 'px')),
      p('facecam.w', int(1, undefined, 'px')),
      p('facecam.h', int(1, undefined, 'px')),
      p('split_cam_height', int(100, 1820, 'px')),
      p('camera.source', select('none', 'facecam', 'vtuber')),
      p('camera.corner', select('top_left', 'top_right', 'bottom_left', 'bottom_right')),
      p('facecam_detect.sample_fps', int(1, 30)),
      p('facecam_detect.min_score', float(0, 1, 0.05)),
      p('facecam_detect.fullcam_face_height', float(0, 1, 0.01)),
      p('facecam_detect.cam_zoom', float(1, 20, 0.1)),
      p('facecam_detect.min_segment_seconds', int(1, undefined, 's')),
      p('facecam_detect.max_gap_seconds', int(0, undefined, 's')),
      p('facecam_detect.inset', float(0, 0.4, 0.01)),
      p('encoder', select('auto', 'nvenc', 'libx264')),
    ],
  },
  {
    id: 'subtitles',
    fields: [
      p('subtitles.enabled', bool),
      p('subtitles.font', { type: 'font' }),
      p('subtitles.size', int(20, 400, 'px')),
      p('subtitles.words_per_chunk', int(1, 8)),
      p('subtitles.uppercase', bool),
      p('subtitles.y', int(0, 1919, 'px')),
      p('subtitles.color', color),
      p('subtitles.highlight_color', color),
      p('subtitles.outline', int(0, 30, 'px')),
    ],
  },
  {
    id: 'title',
    fields: [
      p('title_overlay.enabled', bool),
      p('title_overlay.style', select('box', 'outline')),
      p('title_overlay.font', { type: 'font', auto: true }),
      p('title_overlay.size', int(20, 400, 'px')),
      p('title_overlay.radius', int(0, undefined, 'px')),
      p('title_overlay.pad_x', int(0, undefined, 'px')),
      p('title_overlay.pad_y', int(0, undefined, 'px')),
      p('title_overlay.position', select('above', 'below')),
      p('title_overlay.gap', int(0, undefined, 'px')),
    ],
  },
  {
    id: 'audio',
    fields: [
      p('audio.music', bool),
      p('audio.music_always', bool),
      p('audio.skip_if_music', bool),
      p('audio.music_lufs', int(-60, -6, 'LUFS')),
      p('audio.ducking', bool),
      p('audio.sfx', bool),
      p('audio.sfx_volume', float(0, 2, 0.05)),
      p('audio.max_sfx', int(0, 10)),
      p('audio.both_versions', bool),
      p('loudnorm', bool),
      p('endcard', text),
    ],
  },
  {
    id: 'denoise',
    fields: [
      p('denoise.mode', select('off', 'light', 'strong')),
      p('denoise.light_nr', int(1, 97)),
      p('denoise.strong_mix', float(0, 1, 0.05)),
    ],
  },
  { id: 'overlay', fields: [p('overlay.enabled', bool), p('overlay.file', text)] },
  { id: 'resolve', fields: [p('resolve_export.enabled', bool)] },
  {
    id: 'paths',
    fields: [
      { path: 'app.output_dir', type: 'folder' },
      { path: 'app.data_dir', type: 'folder' },
    ],
  },
  {
    id: 'window',
    fields: [
      { path: 'app.close_to_tray', type: 'bool' },
      { path: 'app.notifications', type: 'bool' },
    ],
  },
  { id: 'review', fields: [{ path: 'app.review_before_render', type: 'bool' }] },
  {
    id: 'daily',
    fields: [
      { path: 'app.daily_check', type: 'select', options: ['off', 'task', 'autostart'] },
      { path: 'app.daily_check_time', type: 'time' },
    ],
  },
];

/** Defaults of the app settings (the pipeline's come from the backend). */
export const APP_DEFAULTS: Record<string, unknown> = {
  'app.close_to_tray': false,
  'app.notifications': true,
  'app.review_before_render': false,
  'app.show_usage': false,
  'app.daily_check': 'off',
  'app.daily_check_time': '06:00',
};

/** The value at a dotted path (`pipeline.subtitles.size`). */
export function getPath(root: unknown, path: string): unknown {
  let value = root;
  for (const key of path.split('.')) {
    if (typeof value !== 'object' || value === null) return undefined;
    value = (value as Record<string, unknown>)[key];
  }
  return value;
}

/** Set the value at a dotted path, creating objects on the way. */
export function setPath(root: Record<string, unknown>, path: string, value: unknown): void {
  const keys = path.split('.');
  const last = keys.pop() ?? '';
  let node = root;
  for (const key of keys) {
    const next = node[key];
    if (typeof next !== 'object' || next === null) node[key] = {};
    node = node[key] as Record<string, unknown>;
  }
  node[last] = value;
}

/** Whether a validation problem (e.g. `pipeline.chat_reactions[0]`) belongs to a field. */
export function belongsTo(problemPath: string, field: Field): boolean {
  return problemPath === field.path || problemPath.startsWith(`${field.path}[`);
}

/** `&HAABBGGRR` (ASS) to `#rrggbb`; alpha is kept separately. */
export function assToHex(ass: string): string {
  const m = /^&H([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(ass);
  return m ? `#${m[4]}${m[3]}${m[2]}`.toLowerCase() : '#ffffff';
}

/** `#rrggbb` to `&HAABBGGRR`, keeping the alpha of `previous`. */
export function hexToAss(hex: string, previous: string): string {
  const alpha = /^&H([0-9a-f]{2})/i.exec(previous)?.[1] ?? '00';
  const [r, g, b] = [hex.slice(1, 3), hex.slice(3, 5), hex.slice(5, 7)];
  return `&H${alpha}${b}${g}${r}`.toUpperCase();
}

/** Why a typed number is not allowed, as an i18n key and its values; null when it is. */
export function numberProblem(
  field: Field,
  raw: string,
): { key: string; values?: Record<string, number> } | null {
  if (field.type !== 'int' && field.type !== 'float') return null;
  const value = Number(raw);
  if (raw.trim() === '' || !Number.isFinite(value)) return { key: 'settings.err.number' };
  if (field.type === 'int' && !Number.isInteger(value)) return { key: 'settings.err.integer' };
  const { min, max } = field;
  if (min !== undefined && max !== undefined && (value < min || value > max))
    return { key: 'settings.err.range', values: { min, max } };
  if (min !== undefined && value < min) return { key: 'settings.err.min', values: { min } };
  if (max !== undefined && value > max) return { key: 'settings.err.max', values: { max } };
  return null;
}
