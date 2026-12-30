// Fake backend for `pnpm dev` in a plain browser (no Tauri), so the UI can be developed and
// screenshotted without installing anything. Never part of a release build (see main.ts).
// `?step=<wizard step>` opens the wizard at that step; `?state=busy` shows an install running.
// `?view=<view>` opens a view with the wizard closed; `?group=<id>` scrolls the settings there.
// `?review=<vod id>` opens the clip review of a VOD (one in status `review`: 2599999997).
// `?update=<version>` offers an app update (#34).
// `?slow=1` answers every command after 3 s, to see the loading states (#146).
import { emit } from '@tauri-apps/api/event';
import { mockConvertFileSrc, mockIPC } from '@tauri-apps/api/mocks';

import type { ClipItem } from './lib/api';
import { nav, type View } from './lib/nav.svelte';
import { STEPS, type Step, wizard } from './lib/wizard/state.svelte';

const GB = 1024 ** 3;
const MB = 1024 ** 2;
const params = new URLSearchParams(location.search);
const busy = params.get('state') === 'busy';
const slow = params.get('slow') === '1';

const DAY = 86_400_000;
const titles = [
  'Ranked bis Diamant – heute klappt es',
  'Community-Abend mit Zuschauerrunden',
  'Neues Update angespielt',
  'Chill-Stream am Sonntag',
  'Turnier-Qualifikation',
  'Speedrun-Versuche',
];
const statuses = ['open', 'running', 'queued', 'review', 'error', 'done'];
const vods = titles.map((title, i) => ({
  id: String(2_600_000_000 - i),
  channel: 'examplechannel',
  title,
  created_at: Date.UTC(2026, 11, 9, 18) - i * 2 * DAY,
  duration_s: 3 * 3600 + i * 1234,
  status: statuses[i],
  error: statuses[i] === 'error' ? 'vod_failed: not enough disk space' : null,
  out_dir: null,
  updated_at: 0,
}));
const vodList = { channel: 'examplechannel', vods, live: [vods[0]?.id], source: 'helix' };
const twitchClipTitles = [
  'Der Moment, als alles schiefging',
  'Clip von zuschauer42',
  '1v4 Clutch in der letzten Runde',
  'Chat rastet aus',
  'Bester Fail des Monats',
  'Ungeplante Gesangseinlage',
];
const twitchClips = twitchClipTitles.map((title, i) => ({
  slug: `MockClip${i}-Ab_${i}`,
  channel: 'examplechannel',
  title,
  created_at: Date.UTC(2026, 11, 10, 20) - i * 0.7 * DAY,
  duration_s: 18 + i * 7,
  views: Math.round(4800 / (i + 1)),
  thumbnail: null,
  status: ['done', 'open', 'open', 'error', 'open', 'open'][i],
  error: i === 3 ? 'clip_failed: the clip was deleted on Twitch' : null,
  out_dir: null,
  updated_at: 0,
}));
const running = {
  state: { state: 'running', vod_id: vods[1]?.id },
  pending: [
    {
      vod_id: vods[2]?.id,
      reselect: false,
      select_only: false,
      clips: [],
      ai_cut: false,
      title: null,
    },
  ],
};

/** `?job=ai`: the AI edits a clip while another edit and an own video wait (#554). */
function aiEdits() {
  const job = (vod_id: string | undefined, clips: number[], source_file: string | null = null) => ({
    vod_id,
    reselect: false,
    select_only: false,
    clips,
    ai_cut: true,
    title: null,
    source_file,
  });
  const vod = vods[3]?.id;
  const events = [
    { type: 'stage', vod, name: 'download', state: 'end' },
    { type: 'stage', vod, name: 'audio', state: 'skip' },
    { type: 'stage', vod, name: 'render', state: 'start' },
  ];
  setTimeout(() => void emit('jobs://events', events), 500);
  return {
    state: { state: 'running', vod_id: vod },
    running: job(vod, [1]),
    pending: [job(vod, [2]), job('file:0123456789abcdef', [], 'D:/Videos/Boss fight.mp4')],
  };
}

/** Two own videos (#515): one runs and goes through its steps, one waits. */
function pickOwnVideos(cut: boolean) {
  const added = ['My edit.mp4', 'Boss fight.mp4'].map((file, i) => ({
    vod_id: `file:0123456789abcde${i}`,
    reselect: false,
    select_only: false,
    clips: [],
    ai_cut: cut,
    title: null,
    source_file: `D:/Videos/${file}`,
  }));
  const vod = added[0]?.vod_id;
  (cut ? ['audio', 'transcribe', 'select', 'render'] : ['audio', 'transcribe', 'render']).forEach(
    (name, i) => {
      const events = [{ type: 'stage', vod, name, state: 'start' }];
      setTimeout(() => void emit('jobs://events', events), 500 + i * 2500);
    },
  );
  const snapshot = {
    state: { state: 'running', vod_id: vod },
    running: added[0],
    pending: added.slice(1),
  };
  return { snapshot, added };
}

const tools = (installed: boolean) => [
  { id: 'ffmpeg', version: '9.1', size: 114 * MB, installed },
  { id: 'twitch-downloader', version: '1.56.6', size: 38 * MB, installed },
  { id: 'yunet', version: '2023mar', size: 227 * 1024, installed },
  { id: 'rnnoise', version: 'cb-2018-08-28', size: 293 * 1024, installed },
];

const LOG = [
  ['app.2026-12-10.log', 'info', 'INFO vod2clips_lib: starting VOD2Clips version="0.1.0"'],
  ['app.2026-12-10.log', 'info', 'INFO vod2clips_lib::jobs: queued vods=["2599999999"]'],
  ['app.2026-12-10.log', 'debug', 'DEBUG vod2clips_lib::sidecar: started core pid=18244'],
  ['core.log', 'info', 'INFO download: 2599999999 at 12.4 MB/s'],
  ['core.log', 'info', 'INFO transcribe: large-v3 on cuda, 9.4x real time'],
  ['core.log', 'warn', 'WARNING facecam: no face in 3 of 40 samples, using the last box'],
  ['core.log', 'info', 'INFO select: 7 highlights, 6 kept after overlap check'],
  ['core.log', 'error', 'ERROR render: clip 4 failed: ffmpeg exited with code 1'],
  ['core.log', 'error', '    Error while opening encoder for output stream #0:0'],
  ['core.log', 'info', 'INFO render: retrying clip 4 with the CPU encoder'],
  ['app.2026-12-10.log', 'info', 'INFO vod2clips_lib::jobs: done vod="2599999999" clips=6'],
] as const;

const clipTitles = [
  'Der Clutch in der letzten Runde',
  'Chat entscheidet: falsche Wahl',
  'Bug lässt mich durch die Wand fallen',
  'Spontaner Karaoke-Moment',
  'Zuschauer schlägt mich im 1v1',
  'Die schnellste Runde des Abends',
  'Raid mit 200 Leuten',
];
const fromTwitch = twitchClips[0];
const clips: ClipItem[] = clipTitles.map((title, i) => {
  const vod = vods[3 + (i >= 4 ? 1 : 0)];
  const dir = `D:/Clips/2026-12-0${3 + (i >= 4 ? 0 : 2)}_${vod?.id ?? ''}`;
  const file = `${String(i + 1).padStart(2, '0')}_clip`;
  return {
    vod_id: vod?.id ?? '',
    source: 'vod',
    vod_title: vod?.title ?? null,
    posted: i === 1 || i === 2,
    index: (i % 4) + 1,
    title,
    hook: 'Das hat niemand kommen sehen',
    caption: `${title} 😅 #twitch #gaming`,
    start: 1800 + i * 640,
    end: 1800 + i * 640 + 28 + i * 3,
    clean_file: `${dir}/ohne_musik/${file}.mp4`,
    music_file: `${dir}/mit_musik/${file}.mp4`,
    created_at: vod?.created_at ?? 0,
    clean_exists: true,
    music_exists: i !== 5,
    ai_file: `${dir}/ki_schnitt/clip.mp4`,
    ai_plan: true,
    resolve_dir: `${dir}/resolve/${file}`,
    premiere: true,
  };
});
// One clip made from a Twitch clip (#136), shown first like the newest source.
if (fromTwitch) {
  const dir = `D:/Clips/2026-12-10_clip_${fromTwitch.slug}`;
  clips.unshift({
    vod_id: `clip:${fromTwitch.slug}`,
    source: 'twitch_clip',
    vod_title: null,
    posted: false,
    index: 1,
    title: fromTwitch.title,
    hook: fromTwitch.title,
    caption: fromTwitch.title,
    start: 0,
    end: fromTwitch.duration_s,
    clean_file: `${dir}/ohne_musik/01_clip.mp4`,
    music_file: `${dir}/mit_musik/01_clip.mp4`,
    created_at: fromTwitch.created_at,
    clean_exists: true,
    music_exists: true,
    ai_file: null,
    ai_plan: false,
    resolve_dir: `${dir}/resolve/01_clip`,
    premiere: true,
  });
}
// One finished video that only got subtitles (#230).
clips.unshift({
  vod_id: 'file:0123456789abcdef',
  source: 'own_video',
  vod_title: null,
  posted: false,
  index: 1,
  title: 'My edit',
  hook: '',
  caption: '',
  start: 0,
  end: 52,
  clean_file: 'D:/Clips/2026-12-12_file_My_edit/ohne_musik/My_edit.mp4',
  music_file: null,
  created_at: Date.UTC(2026, 11, 12),
  clean_exists: true,
  music_exists: false,
  ai_file: null,
  ai_plan: false,
  resolve_dir: null,
  premiere: false,
});
/** A coloured 9:16 placeholder instead of a video frame. */
const thumb = (path: string) => {
  const hue = [...path].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7);
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 16"><defs><linearGradient id="g" x2="0" y2="1"><stop offset="0" stop-color="hsl(${hue} 45% 38%)"/><stop offset="1" stop-color="hsl(${(hue + 50) % 360} 40% 16%)"/></linearGradient></defs><rect width="9" height="16" fill="url(#g)"/></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
};

const asset = (kind: string, name: string, size: number, problem: string | null = null) => ({
  kind,
  name,
  path: `D:/VOD2Clips/assets/${kind === 'font' ? 'fonts' : kind}/${name}`,
  size,
  problem,
  family: kind === 'font' ? 'Anton' : null,
});
const references = [
  {
    name: 'boss-fail.mp4',
    note: 'Trockener Hook, die Pointe kommt sofort.',
    profile: {
      duration_s: 23.8,
      cuts_per_minute: 15.1,
      words_per_minute: 172,
      hook: 'Ich habe genau einen Job in diesem Team',
      text: 'Ich habe genau einen Job in diesem Team und den habe ich gerade verloren.',
    },
  },
  {
    name: 'clutch-reaktion.mp4',
    note: '',
    profile: {
      duration_s: 31.2,
      cuts_per_minute: 5.8,
      words_per_minute: 96,
      hook: '',
      text: 'Nein. Nein. Das ist nicht passiert.',
    },
  },
];

const assetFiles = [
  asset('music', 'Chill/Abendlicht.mp3', 4_812_000),
  asset('music', 'Chill/Nachtfahrt.mp3', 5_230_000),
  asset('music', 'Hype/Bass Drop.mp3', 3_904_000),
  asset('music', 'Hype/Endspurt.wav', 21_400_000),
  asset('music', 'Spannung.m4a', 2_610_000),
  asset('sfx', 'whoosh.wav', 88_000),
  asset('sfx', 'vine-boom.mp3', 41_000),
  asset('overlay', 'Overlay.png', 412_000),
  asset('overlay', 'Stream/Winter.png', 398_000),
  asset('font', 'Anton-Regular.ttf', 161_000),
];

// Empty: the Assets tab asks to choose one (#220)
let activeOverlay = '';

const sentence = (start: number, text: string) =>
  text.split(' ').map((word, i) => ({
    start: start + i * 0.45,
    end: start + i * 0.45 + 0.4,
    word: ` ${word}`,
  }));
const reviewClips = [
  {
    start: 4021.3,
    end: 4058.9,
    title: 'Der unmögliche Clutch',
    hook: '1 GEGEN 4 MIT 3 HP',
    caption: 'Niemand hat daran geglaubt #clutch #ranked',
    reason: 'Chat explodiert, lauteste Stelle des Streams',
    music: 'Hype/Endspurt.wav',
    sfx: [{ file: 'vine-boom.mp3', at: 31.2 }],
    words: sentence(4021.8, 'okay okay ich hab noch drei HP und die sind zu viert'),
    words_edited: false,
    cut_seconds: 33.3,
    pause_cuts: [
      [4033, 4035.4],
      [4044.2, 4046.1],
    ],
  },
  {
    start: 6112.0,
    end: 6139.5,
    title: 'Zuschauer gibt den Tipp',
    hook: 'CHAT HATTE RECHT',
    caption: 'Ich hätte auf euch hören sollen',
    reason: 'Lustiger Moment mit dem Chat',
    music: '',
    sfx: [],
    words: sentence(6113, 'Moment ihr habt recht das ist der andere Weg'),
    words_edited: true,
  },
  {
    start: 4310.5,
    end: 4334,
    title: 'Die Reaktion danach',
    hook: 'ER KANN ES NICHT FASSEN',
    caption: 'Fünf Minuten später',
    reason: 'Pointe zum Clutch davor',
    music: '',
    sfx: [],
    words: sentence(4311, 'das glaubt mir doch keiner ich hab das nicht mal geclippt'),
    words_edited: false,
  },
];
let reviewed: Record<string, unknown>[] = reviewClips.map((c) => ({ ...c }));

/** The backend's pipeline defaults (see `config/pipeline.rs`). */
const pipelineDefaults = {
  channel: '',
  max_vods_per_run: 1,
  look_back_vods: 3,
  quality: '1080p60',
  download_threads: 6,
  parallel_renders: 0,
  download_audio_only: true,
  keep_vod: false,
  keep_editor_previews: true,
  clips_per_vod: 10,
  clips_max_per_vod: 20,
  clip_min_seconds: 15,
  clip_max_seconds: 45,
  candidate_count: 30,
  candidate_window_seconds: 150,
  chat_reactions: [] as string[],
  transcribe_mode: 'auto',
  whisper_model: 'large-v3-turbo',
  whisper_model_cpu: 'small',
  whisper_device: 'auto',
  language: 'de',
  ai: {
    provider: 'claude',
    cut_model: 'same',
    codex_model: '',
    local_url: 'http://localhost:11434/v1',
    local_model: '',
  },
  claude_model: 'sonnet',
  claude_timeout_seconds: 900,
  layout: 'auto',
  blur_fg_zoom: 1.25,
  crop_center_x: 0.5,
  facecam: { x: 1440, y: 0, w: 480, h: 270 },
  split_cam_height: 620,
  facecam_detect: {
    sample_fps: 2,
    min_score: 0.7,
    fullcam_face_height: 0.2,
    cam_zoom: 5,
    min_segment_seconds: 3,
    max_gap_seconds: 8,
    inset: 0.03,
  },
  encoder: 'auto',
  loudnorm: true,
  subtitles: {
    enabled: true,
    font: 'Anton',
    size: 140,
    words_per_chunk: 2,
    uppercase: true,
    y: 1150,
    color: '&H00FFFFFF',
    highlight_color: '&H00D84FFF',
    outline: 7,
  },
  title_overlay: {
    enabled: true,
    style: 'box',
    size: 80,
    radius: 26,
    pad_x: 30,
    pad_y: 14,
    position: 'above',
    gap: 14,
  },
  audio: {
    music: true,
    sfx: true,
    sfx_volume: 0.8,
    max_sfx: 3,
    music_always: true,
    skip_if_music: true,
    ducking: true,
    both_versions: true,
    music_lufs: -30,
  },
  endcard: '',
  denoise: { mode: 'light', light_nr: 12, strong_mix: 0.85 },
  overlay: { enabled: true, file: 'overlay/Overlay.png' },
  resolve_export: { enabled: true, word_highlight: false },
  prompt: {
    channel_name: 'Example',
    title_examples: ['ER KANN DIE UHR NICHT LESEN', 'DER CHAT HATTE RECHT'],
    chat_hints: ['KEKW: lautes Lachen', 'Copium: Hoffnung wider besseres Wissen'],
    learn_from_review: true,
    viewer_clips: true,
  },
  transcribe: {
    hotwords: ['Example', 'Creeper'],
    replacements: ['crieper = Creeper'],
    second_pass: true,
  },
  cuts: { enabled: true, min_pause_seconds: 0.8, padding_seconds: 0.15 },
  triggers: {
    enabled: true,
    phrases: ['clip das', 'clippt das', 'clip that', 'clip it'],
    lead_seconds: 35,
  },
  camera: { source: 'facecam', corner: 'top_right' },
};

const later = (answer: () => unknown) =>
  new Promise((resolve) => setTimeout(() => resolve(answer()), 3000));

/** A drawn logo for the overlay files (#221): the dev server has no asset protocol. */
function demoLogo(): string | null {
  const canvas = document.createElement('canvas');
  [canvas.width, canvas.height] = [480, 160];
  const ctx = canvas.getContext('2d');
  if (!ctx) return null;
  ctx.fillStyle = '#7c3aed';
  ctx.beginPath();
  ctx.roundRect(0, 20, 480, 120, 60);
  ctx.fill();
  ctx.fillStyle = '#fff';
  ctx.font = 'bold 64px sans-serif';
  ctx.textAlign = 'center';
  ctx.textBaseline = 'middle';
  ctx.fillText('DEMO', 240, 82);
  return canvas.toDataURL('image/png');
}

export function installDevMocks() {
  mockConvertFileSrc('windows');
  const internals = (
    window as unknown as {
      __TAURI_INTERNALS__: { convertFileSrc: (path: string, protocol?: string) => string };
    }
  ).__TAURI_INTERNALS__;
  const convert = internals.convertFileSrc;
  const logo = demoLogo();
  internals.convertFileSrc = (path, protocol) =>
    logo && /[/\\]overlay[/\\].+\.png$/i.test(path) ? logo : convert(path, protocol);
  mockIPC((cmd, args) => (slow ? later(() => answer(cmd, args)) : answer(cmd, args)), {
    shouldMockEvents: true,
  });

  function answer(cmd: string, args: unknown): unknown {
    switch (cmd) {
      case 'system_check':
        return {
          nvidia_gpu: true,
          data_dir: String.raw`C:\Users\Demo\AppData\Local\VOD2Clips`,
          free_bytes: 412 * GB,
          needed_bytes: 19 * GB,
          webview2: '143.0.3650.75',
        };
      case 'runtime_status':
        // `?runtime=ready` shows the model download (#333)
        return { state: params.get('runtime') ?? 'missing', cuda: true, root: '' };
      case 'whisper_model_fetch':
        void emit('model://progress', { model: 'large-v3-turbo', pct: 38 });
        return new Promise(() => {});
      case 'runtime_install':
        void emit('runtime://progress', { step: 'sync_packages', pct: null });
        return new Promise(() => {}); // stays busy for the screenshot
      case 'setup_finish':
        return null;
      case 'tools_status':
        return { dir: '', tools: tools(false), system_ffmpeg: { Ok: '7.1.1' } };
      case 'tools_install':
        void emit('tools://progress', { id: 'twitch-downloader', pct: 63 });
        return new Promise(() => {});
      case 'settings_load':
      case 'settings_save':
        return {
          config: {
            schema_version: 1,
            app: {
              locale: '',
              output_dir: '',
              data_dir: '',
              close_to_tray: false,
              notifications: true,
              daily_check: 'off',
              daily_check_time: '06:00',
              show_usage: params.get('usage') === 'on', // `?usage=on` shows the usage cards (#166)
            },
            pipeline: { ...pipelineDefaults, channel: 'examplechannel' },
          },
          problems: [],
          exists: true,
          path: '',
          output_dir: String.raw`C:\Users\Demo\Videos\VOD2Clips`,
        };
      case 'settings_defaults':
        return {
          ...pipelineDefaults,
          prompt: {
            channel_name: '',
            title_examples: [],
            chat_hints: [],
            learn_from_review: true,
            viewer_clips: true,
          },
          transcribe: { hotwords: [], replacements: [], second_pass: false },
          cuts: { enabled: false, min_pause_seconds: 0.8, padding_seconds: 0.15 },
          camera: { source: '', corner: '' },
        };
      case 'settings_validate':
        return [];
      case 'pick_folder':
        return String.raw`D:\Streams\TikTok`;
      case 'twitch_status':
        return null;
      case 'learned_count':
        return 14;
      case 'learned_forget':
        return null;
      case 'previews_usage':
        return 734_003_200;
      case 'previews_delete':
        return 734_003_200;
      case 'tiktok_status':
        return {
          client_key: 'demo-client-key',
          user: { open_id: 'demo', display_name: 'Demo' },
          stats: false,
        };
      case 'tiktok_stats':
        return {
          stats: clips.slice(1, 3).map((c, i) => ({
            file: c.music_file ?? c.clean_file,
            views: 1840 * (i * 9 + 1),
            likes: 96 * (i * 7 + 1),
            comments: 12,
            shares: 4,
          })),
          reconnect: params.has('reconnect'),
        };
      case 'tiktok_set_app':
      case 'tiktok_remove_app':
      case 'tiktok_logout':
        return null;
      case 'tiktok_login':
        return new Promise(() => {});
      case 'tiktok_upload_draft':
        return 'v_inbox_file~v2.demo';
      case 'tiktok_draft_status':
        return { state: 'in_inbox' };
      case 'tiktok_draft':
        return null;
      case 'youtube_status':
        return {
          client_id: 'demo.apps.googleusercontent.com',
          channel: { id: 'UCdemo', title: 'Demo' },
        };
      case 'youtube_set_app':
      case 'youtube_remove_app':
      case 'youtube_logout':
      case 'youtube_open':
      case 'youtube_uploaded':
        return null;
      case 'youtube_login':
        return new Promise(() => {});
      case 'youtube_upload':
        return { file: '', video_id: 'demo', privacy: 'private', sent_at: Date.now() };
      case 'twitch_login_start':
        return {
          user_code: 'WDJB-MJHT',
          verification_uri: 'https://www.twitch.tv/activate',
          expires_in_s: 1800,
        };
      case 'twitch_open_activation':
      case 'open_support_page':
        return null;
      case 'update_check':
        return params.get('update');
      case 'twitch_login_wait':
        return new Promise(() => {});
      case 'codex_status':
        return { state: 'outdated', path: String.raw`C:\Users\Demo\codex.cmd`, version: '0.46.0' };
      case 'local_models':
        return ['example-model:8b', 'example-model:14b'];
      case 'claude_status':
        return {
          state: 'installed',
          path: String.raw`C:\Users\Demo\.local\bin\claude.exe`,
          version: '2.1.340',
          auth: { state: 'logged_in', method: 'claude.ai', subscription: 'max' },
        };
      case 'vods_list':
      case 'vods_refresh':
        return vodList;
      case 'tray_update':
        return null;
      case 'notify':
        return false;
      case 'schedule_status':
        return { legacy_task: true, task: false, autostart: false };
      case 'jobs_state':
        if (params.get('state') === 'idle') return { state: { state: 'idle' }, pending: [] };
        return params.get('job') === 'ai' ? aiEdits() : running;
      case 'usage_summary': {
        const totals = (calls: number, cost: number) => ({
          calls,
          input: 41_000 * calls,
          cache_write: 18_000 * calls,
          cache_read: 260_000 * calls,
          output: 2_400 * calls,
          cost_usd: cost,
          duration_s: 95 * calls,
        });
        return {
          current_run: totals(1, 0.38),
          last_5h: totals(2, 0.71),
          today: totals(3, 1.04),
          last_7_days: totals(14, 4.86),
        };
      }
      case 'assets_list':
        return {
          dir: 'D:/VOD2Clips/assets',
          active_overlay: activeOverlay,
          files: assetFiles,
        };
      case 'assets_use_overlay':
        activeOverlay = `overlay/${(args as { name: string }).name}`;
        return null;
      case 'assets_pick':
        return [];
      case 'references_list':
        return references;
      case 'references_pick':
        return 'C:/Users/Demo/Videos/example-style.mp4';
      case 'references_add':
        return new Promise((resolve) =>
          setTimeout(() => {
            references.push(
              ...references.slice(0, 1).map((r) => ({ ...r, name: 'example-style.mp4' })),
            );
            resolve([...references]);
          }, 2000),
        );
      case 'fonts_installed':
        return [
          'Arial',
          'Bahnschrift',
          'Comic Sans MS',
          'Georgia',
          'Impact',
          'Segoe UI',
          'Verdana',
        ].map((family) => ({ family, path: `C:/Windows/Fonts/${family.replaceAll(' ', '')}.ttf` }));
      case 'review_load': {
        const id = (args as { vodId?: string } | undefined)?.vodId ?? '';
        if (fromTwitch && id === `clip:${fromTwitch.slug}`) {
          const end = fromTwitch.duration_s;
          const twitch = { start: 0, end, title: fromTwitch.title, hook: fromTwitch.title };
          return [{ ...reviewClips[0], ...twitch, sfx: [], words: [], source_seconds: end }];
        }
        return reviewed;
      }
      case 'review_twitch_moments': // the second suggestion was already made (#328)
        return reviewClips.slice(1, 2).map((c) => ({ ...c, title: 'Clip der Zuschauer' }));
      case 'review_save':
        reviewed = (args as { clips: Record<string, unknown>[] }).clips;
        return null;
      case 'review_combine': {
        const { numbers } = args as { numbers: number[] };
        const parts = numbers
          .map((n) => reviewed[n - 1] ?? {})
          .sort((a, b) => Number(a['start']) - Number(b['start']));
        const segments = parts.map((c) => ({ start: Number(c['start']), end: Number(c['end']) }));
        for (const c of parts) c['discarded'] = true;
        reviewed.push({
          ...parts[0],
          discarded: false,
          duplicate: false,
          reason: '',
          cut_seconds: null,
          pause_cuts: [],
          end: segments.at(-1)?.end,
          words: parts.flatMap((c) => c['words']),
          segments,
          removed: segments.slice(1).map((s, i) => [segments[i]?.end, s.start]),
          combined_from: numbers,
        });
        return reviewed.length;
      }
      case 'review_split': {
        const combined = reviewed[(args as { number: number }).number - 1] ?? {};
        combined['discarded'] = true;
        for (const n of combined['combined_from'] as number[])
          Object.assign(reviewed[n - 1] ?? {}, { discarded: false });
        return null;
      }
      case 'review_chat_activity': {
        const { from, to } = args as { from: number; to: number };
        return Array.from({ length: Math.max(0, Math.ceil(to - from)) }, (_, i) =>
          Math.round(3 + 2 * Math.sin(i / 4) + (i % 37 === 0 ? 25 : 0)),
        );
      }
      case 'review_preview':
      case 'review_proxy':
        // A section from Twitch takes a few seconds; the file does not exist in the browser
        return new Promise((resolve) =>
          setTimeout(
            () => resolve({ file: 'D:/VOD2Clips/data/preview/01_92_133.mp4', start: 3, end: 38 }),
            1500,
          ),
        );
      case 'review_still':
        throw 'the frame needs the app';
      case 'clips_list':
        // The first VOD clips lie where the selection has their words.
        return clips.map((c) => {
          const stored = c.source === 'vod' && c.vod_id === vods[3]?.id && reviewClips[c.index - 1];
          return stored ? { ...c, start: stored.start, end: stored.end } : c;
        });
      case 'clip_ai_plan':
        return {
          hook: 'GEO PROFI',
          caption: '',
          bleep: [],
          segments: [
            [0, 12.4, 'split', null, true],
            [12.4, 15, 'cam', null, false],
            [15, 21.5, 'game', { part: 'game', x: 0.4, y: 0.5, factor: 1.5 }, true],
          ].map(([start, end, view, zoom, hook]) => ({
            start,
            end,
            view,
            zoom,
            hook,
            speed: 1,
            hold: 0,
            effect: 'none',
            subtitles: true,
            subtitles_y: null,
            hook_y: null,
            text: '',
            sound: '',
          })),
        };
      case 'jobs_ai_change':
        return running;
      case 'twitch_clips_list':
        return new Promise((resolve) =>
          setTimeout(() => resolve({ channel: 'examplechannel', clips: twitchClips }), 600),
        );
      case 'jobs_enqueue_twitch_clips':
        return running;
      case 'own_videos_pick':
        return ['D:/Videos/My edit.mp4', 'D:/Videos/Boss fight.mp4'];
      case 'own_videos_check':
        return { videos: (args as { files: string[] }).files, rejected: [] };
      case 'jobs_add_own_videos':
        return pickOwnVideos((args as { cut: boolean }).cut);
      case 'clip_thumbnail':
        return thumb(String((args as { path: string }).path));
      case 'clip_reveal':
      case 'clip_open_in':
        return null;
      case 'clips_delete':
        return (args as { clips: unknown[] }).clips.length;
      case 'clip_set_caption': {
        const { vodId, index, caption } = args as { vodId: string; index: number; caption: string };
        const clip = clips.find((c) => c.vod_id === vodId && c.index === index);
        if (clip) clip.caption = caption;
        return null;
      }
      case 'clips_set_posted': {
        const { clips: set, posted } = args as {
          clips: { vod_id: string; index: number }[];
          posted: boolean;
        };
        for (const c of clips)
          if (set.some((r) => r.vod_id === c.vod_id && r.index === c.index)) c.posted = posted;
        return null;
      }
      case 'clip_editors':
        return ['resolve', 'premiere'];
      case 'logs_search': {
        const order = ['trace', 'debug', 'info', 'warn', 'error'];
        const { query, level } = args as { query: string; level: string | null };
        const lines = LOG.map(([file, lvl, text], i) => ({
          file,
          level: lvl,
          text: `2026-12-10T21:${String(14 + i).padStart(2, '0')}:07Z ${text}`,
        })).filter(
          (l) =>
            l.text.toLowerCase().includes(query.toLowerCase()) &&
            (level === null || order.indexOf(l.level) >= order.indexOf(level)),
        );
        return { lines, total: lines.length, dir: null };
      }
      default:
        return Promise.reject(`${cmd} is not mocked`);
    }
  }

  const view = params.get('view');
  if (view) {
    wizard.dismiss();
    nav.go(view as View);
    // `?group=<id>` scrolls the settings to a group (for screenshots).
    const group = params.get('group');
    const review = params.get('review');
    if (review) nav.openReview(review);
    if (group) setTimeout(() => document.getElementById(`group-${group}`)?.scrollIntoView(), 1500);
    // The running VOD's progress, as the queue would send it.
    setTimeout(() => {
      const vod = vods[1]?.id;
      void emit('jobs://events', [
        { type: 'stage', vod, name: 'download', state: 'start' },
        { type: 'stage', vod, name: 'download', state: 'end' },
        { type: 'stage', vod, name: 'audio', state: 'start' },
        { type: 'stage', vod, name: 'audio', state: 'end' },
        { type: 'stage', vod, name: 'transcribe', state: 'start' },
        {
          type: 'progress',
          vod: vods[1]?.id,
          stage: 'transcribe',
          pct: 58,
          eta_s: 1260,
          speed: 9.4,
          unit: 'x',
        },
      ]);
    }, 300);
  }

  const step = params.get('step');
  if (step && (STEPS as readonly string[]).includes(step)) {
    wizard.restart();
    wizard.go(step as Step);
  }
  if (busy) {
    // Click the step's install button once it is rendered.
    const timer = setInterval(() => {
      const button = document.querySelector<HTMLButtonElement>(
        'main .btn-primary:not(footer *), main .btn-secondary:not(footer *)',
      );
      if (button) {
        clearInterval(timer);
        button.click();
      }
    }, 50);
  }
}
