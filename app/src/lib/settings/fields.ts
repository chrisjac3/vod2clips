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

/** Reads a setting by its dotted path, for the conditions below. */
export type Getter = (path: string) => unknown;

export type Field = {
  path: string;
  /** Expert value: shown in the group's collapsed "Advanced" part (#218). */
  advanced?: true;
  /** Shown only while this holds, e.g. while the feature's switch is on (#218). */
  when?: (get: Getter) => boolean;
} & FieldType;
export type Group = { id: string; fields: Field[] };
/** One page of the settings: what the user wants to set, made of groups (#218). */
export type Category = { id: string; groups: Group[] };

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
const adv = (field: Field): Field => ({ ...field, advanced: true });
const when = (field: Field, condition: (get: Getter) => boolean): Field => ({
  ...field,
  when: condition,
});
/** While a switch is not off (an unset switch counts as on: the defaults turn these on). */
const on = (path: string) => (get: Getter) => get(`pipeline.${path}`) !== false;
/** While a choice is one of these, or not set yet. */
const oneOf =
  (path: string, ...values: string[]) =>
  (get: Getter) => {
    const value = get(path);
    return value === undefined || value === '' || values.includes(String(value));
  };
const not = (path: string, value: string) => (get: Getter) => get(path) !== value;

/** faster-whisper models worth offering, most accurate first (#163). */
export const WHISPER_MODELS = ['large-v3', 'large-v3-turbo', 'medium', 'small', 'base'] as const;
const whisper = (recommended: string): FieldType => ({
  type: 'select',
  options: WHISPER_MODELS,
  recommended,
  about: 'settings.whisper',
});

const claudeModel: FieldType = {
  type: 'select',
  options: ['sonnet', 'opus', 'haiku'],
  recommended: 'sonnet',
  about: 'settings.claude',
};

// Every field names its key with the `p` helper: a Rust test reads them to check every key.
const subtitlesOn = on('subtitles.enabled');
const hookOn = on('title_overlay.enabled');
const logoOn = on('overlay.enabled');
const musicOn = on('audio.music');
const provider = 'pipeline.ai.provider';
const layout = 'pipeline.layout';

export const CATEGORIES: Category[] = [
  {
    id: 'channel',
    groups: [
      {
        id: 'channel',
        fields: [
          p('channel', text),
          p('max_vods_per_run', int(1)),
          p('look_back_vods', int(1)),
          p('download_audio_only', bool),
          p('quality', { type: 'select', options: QUALITIES }),
          adv(p('download_threads', int(1, 32))),
          p('keep_vod', bool),
          p('keep_editor_previews', bool),
        ],
      },
      {
        id: 'daily',
        fields: [
          { path: 'app.daily_check', type: 'select', options: ['off', 'task', 'autostart'] },
          when({ path: 'app.daily_check_time', type: 'time' }, not('app.daily_check', 'off')),
        ],
      },
    ],
  },
  {
    id: 'clips',
    groups: [
      {
        id: 'clips',
        fields: [
          p('clips_per_vod', int(1)),
          p('clips_max_per_vod', int(1)),
          p('clip_min_seconds', int(1, undefined, 's')),
          p('clip_max_seconds', int(2, undefined, 's')),
          p('cuts.enabled', bool),
          when(p('cuts.min_pause_seconds', float(0.3, 5, 0.1)), on('cuts.enabled')),
          when(p('cuts.padding_seconds', float(0, 1, 0.05)), on('cuts.enabled')),
          p('triggers.enabled', bool),
          when(p('triggers.phrases', list), on('triggers.enabled')),
          adv(when(p('triggers.lead_seconds', int(5, 120, 's')), on('triggers.enabled'))),
          adv(p('candidate_count', int(1))),
          adv(p('candidate_window_seconds', int(10, undefined, 's'))),
          adv(p('chat_reactions', list)),
        ],
      },
      { id: 'review', fields: [{ path: 'app.review_before_render', type: 'bool' }] },
    ],
  },
  {
    id: 'look',
    groups: [
      {
        id: 'layout',
        fields: [
          p('layout', select('auto', 'split', 'blur', 'crop')),
          p('camera.source', select('none', 'facecam', 'vtuber')),
          when(
            p('camera.corner', select('top_left', 'top_right', 'bottom_left', 'bottom_right')),
            not('pipeline.camera.source', 'none'),
          ),
          p('split_cam_height', int(100, 1820, 'px')),
          adv(when(p('blur_fg_zoom', float(1, 3, 0.05)), oneOf(layout, 'auto', 'blur'))),
          adv(when(p('crop_center_x', float(0, 1, 0.01)), oneOf(layout, 'auto', 'crop'))),
          adv(p('facecam.x', int(0, undefined, 'px'))),
          adv(p('facecam.y', int(0, undefined, 'px'))),
          adv(p('facecam.w', int(1, undefined, 'px'))),
          adv(p('facecam.h', int(1, undefined, 'px'))),
          adv(p('facecam_detect.sample_fps', int(1, 30))),
          adv(p('facecam_detect.min_score', float(0, 1, 0.05))),
          adv(p('facecam_detect.fullcam_face_height', float(0, 1, 0.01))),
          adv(p('facecam_detect.cam_zoom', float(1, 20, 0.1))),
          adv(p('facecam_detect.min_segment_seconds', int(1, undefined, 's'))),
          adv(p('facecam_detect.max_gap_seconds', int(0, undefined, 's'))),
          adv(p('facecam_detect.inset', float(0, 0.4, 0.01))),
        ],
      },
      {
        id: 'subtitles',
        fields: [
          p('subtitles.enabled', bool),
          when(p('subtitles.font', { type: 'font' }), subtitlesOn),
          when(p('subtitles.size', int(20, 400, 'px')), subtitlesOn),
          when(p('subtitles.words_per_chunk', int(1, 8)), subtitlesOn),
          when(p('subtitles.uppercase', bool), subtitlesOn),
          when(p('subtitles.y', int(0, 1919, 'px')), subtitlesOn),
          when(p('subtitles.color', color), subtitlesOn),
          when(p('subtitles.highlight_color', color), subtitlesOn),
          when(p('subtitles.outline', int(0, 30, 'px')), subtitlesOn),
        ],
      },
      {
        id: 'title',
        fields: [
          p('title_overlay.enabled', bool),
          when(p('title_overlay.style', select('box', 'outline')), hookOn),
          when(p('title_overlay.font', { type: 'font', auto: true }), hookOn),
          when(p('title_overlay.size', int(20, 400, 'px')), hookOn),
          when(p('title_overlay.position', select('above', 'below')), hookOn),
          when(p('title_overlay.gap', int(0, undefined, 'px')), hookOn),
          adv(when(p('title_overlay.radius', int(0, undefined, 'px')), hookOn)),
          adv(when(p('title_overlay.pad_x', int(0, undefined, 'px')), hookOn)),
          adv(when(p('title_overlay.pad_y', int(0, undefined, 'px')), hookOn)),
        ],
      },
      {
        id: 'overlay',
        fields: [
          p('overlay.enabled', bool),
          when(p('overlay.source', select('image', 'name')), on('overlay.enabled')),
          when(
            p('overlay.file', text),
            (get) => logoOn(get) && oneOf('pipeline.overlay.source', 'image')(get),
          ),
          when(
            p('overlay.name_style', select('outline', 'box', 'handle')),
            (get) => logoOn(get) && get('pipeline.overlay.source') === 'name',
          ),
          when(p('overlay.layouts', select('split', 'all')), on('overlay.enabled')),
        ],
      },
    ],
  },
  {
    id: 'audio',
    groups: [
      {
        id: 'audio',
        fields: [
          p('audio.music', bool),
          when(p('audio.music_always', bool), musicOn),
          when(p('audio.skip_if_music', bool), musicOn),
          when(p('audio.music_lufs', int(-60, -6, 'LUFS')), musicOn),
          when(p('audio.ducking', bool), musicOn),
          p('audio.sfx', bool),
          when(p('audio.sfx_volume', float(0, 2, 0.05)), on('audio.sfx')),
          when(p('audio.max_sfx', int(0, 10)), on('audio.sfx')),
          p('audio.both_versions', bool),
          p('endcard', text),
          adv(p('loudnorm', bool)),
        ],
      },
      {
        id: 'denoise',
        fields: [
          p('denoise.mode', select('off', 'light', 'strong')),
          adv(when(p('denoise.light_nr', int(1, 97)), oneOf('pipeline.denoise.mode', 'light'))),
          adv(
            when(
              p('denoise.strong_mix', float(0, 1, 0.05)),
              oneOf('pipeline.denoise.mode', 'strong'),
            ),
          ),
        ],
      },
    ],
  },
  {
    id: 'ai',
    groups: [
      {
        id: 'claude',
        fields: [
          p('ai.provider', select('claude', 'codex', 'local')),
          when(p('claude_model', claudeModel), oneOf(provider, 'claude')),
          when(
            p('ai.cut_model', select('same', 'sonnet', 'opus', 'haiku')),
            oneOf(provider, 'claude'),
          ),
          when(p('ai.codex_model', text), oneOf(provider, 'codex')),
          when(p('ai.local_url', text), oneOf(provider, 'local')),
          when(p('ai.local_model', text), oneOf(provider, 'local')),
          { path: 'app.show_usage', type: 'bool' },
          p('prompt.channel_name', text),
          p('prompt.title_examples', list),
          p('prompt.chat_hints', list),
          p('prompt.learn_from_review', bool),
          p('prompt.viewer_clips', bool),
          adv(p('claude_timeout_seconds', int(30, undefined, 's'))),
        ],
      },
      {
        id: 'transcription',
        fields: [
          p('transcribe_mode', select('auto', 'full', 'candidates')),
          p('whisper_model', whisper('large-v3-turbo')),
          p('language', text),
          p('transcribe.hotwords', list),
          p('transcribe.replacements', list),
          p('transcribe.second_pass', bool),
          adv(p('whisper_model_cpu', whisper('small'))),
          adv(p('whisper_device', select('auto', 'cuda', 'cpu'))),
        ],
      },
    ],
  },
  {
    id: 'app',
    groups: [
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
      {
        id: 'resolve',
        fields: [
          p('resolve_export.enabled', bool),
          when(p('resolve_export.word_highlight', bool), on('resolve_export.enabled')),
        ],
      },
      // No settings fields: TikTokCard keeps app keys and login in the credential store (#127).
      { id: 'tiktok', fields: [] },
      // The same for YouTubeCard (#561).
      { id: 'youtube', fields: [] },
      {
        id: 'render',
        fields: [
          adv(p('encoder', select('auto', 'nvenc', 'videotoolbox', 'qsv', 'amf', 'libx264'))),
          adv(p('parallel_renders', int(0, 8))),
        ],
      },
    ],
  },
];

export const GROUPS: Group[] = CATEGORIES.flatMap((c) => c.groups);

/** Whether a field is shown with the current values (its condition holds, or it has none). */
export function shown(field: Field, get: Getter): boolean {
  return field.when?.(get) ?? true;
}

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
