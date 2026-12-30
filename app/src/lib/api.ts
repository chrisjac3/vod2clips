// Typed wrappers around the Tauri commands and events of the Rust backend.
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

export type SystemCheck = {
  nvidia_gpu: boolean;
  data_dir: string;
  free_bytes: number | null;
  needed_bytes: number;
  webview2: string | null;
};

export type RuntimeInfo = {
  state: 'missing' | 'outdated' | 'ready';
  reason?: string;
  cuda: boolean;
  root: string;
};
export type RuntimeStep = 'download_uv' | 'install_python' | 'sync_packages';
export type RuntimeProgress = { step: RuntimeStep; pct: number | null };

export type FfmpegProblem =
  | { reason: 'not_found' }
  | { reason: 'too_old'; version: string }
  | { reason: 'missing_filters'; filters: string[] };
export type ToolInfo = { id: string; version: string; size: number; installed: boolean };
export type ToolsStatus = {
  dir: string;
  tools: ToolInfo[];
  system_ffmpeg: { Ok: string } | { Err: FfmpegProblem };
};
export type ToolProgress = { id: string; pct: number };
export type ModelProgress = { model: string; pct: number };

export const api = {
  systemCheck: () => invoke<SystemCheck>('system_check'),
  runtimeStatus: () => invoke<RuntimeInfo>('runtime_status'),
  runtimeInstall: (repair: boolean) => invoke<RuntimeInfo>('runtime_install', { repair }),
  toolsStatus: () => invoke<ToolsStatus>('tools_status'),
  toolsInstall: (useSystemFfmpeg: boolean) =>
    invoke<ToolsStatus>('tools_install', { useSystemFfmpeg }),
  whisperModelFetch: () => invoke<null>('whisper_model_fetch'),
};

/** Opens the maintainer's Buy Me a Coffee page in the browser (the URL is fixed in Rust). */
export const openSupportPage = () => invoke<null>('open_support_page');

/** App updates (#34): the newer version, or `null`; installing restarts the app. */
export const updateApi = {
  check: () => invoke<string | null>('update_check'),
  install: () => invoke<null>('update_install'),
};

export function onRuntimeProgress(cb: (p: RuntimeProgress) => void): Promise<UnlistenFn> {
  return listen<RuntimeProgress>('runtime://progress', (e) => cb(e.payload));
}

export function onToolProgress(cb: (p: ToolProgress) => void): Promise<UnlistenFn> {
  return listen<ToolProgress>('tools://progress', (e) => cb(e.payload));
}

export function onModelProgress(cb: (p: ModelProgress) => void): Promise<UnlistenFn> {
  return listen<ModelProgress>('model://progress', (e) => cb(e.payload));
}

/** The message of a rejected command (commands reject with a string). */
export function errorText(error: unknown): string {
  return typeof error === 'string' ? error : error instanceof Error ? error.message : String(error);
}

export type FieldError = { path: string; message: string };
// The settings document is owned by the Rust backend; the UI edits a few known fields.
export type Config = {
  schema_version: number;
  app: {
    locale: string;
    output_dir: string;
    data_dir: string;
    close_to_tray?: boolean;
    review_before_render?: boolean;
    show_usage?: boolean;
    notifications?: boolean;
    daily_check?: 'off' | 'task' | 'autostart';
    daily_check_time?: string;
    /** `<vod id>/<number>` of the clip behind the previews; empty: the newest, `none`: no clip. */
    preview_clip?: string;
    /** The first-run wizard was finished or closed (#504). */
    setup_done?: boolean;
    [key: string]: unknown;
  };
  pipeline: { channel: string; [key: string]: unknown };
};
export type Settings = {
  config: Config;
  problems: FieldError[];
  exists: boolean;
  path: string;
  output_dir: string | null;
};
export type SaveError =
  { kind: 'invalid'; problems: FieldError[] } | { kind: 'other'; message: string };

export type TwitchUser = { login: string; user_id: string };
export type TwitchPrompt = { user_code: string; verification_uri: string; expires_in_s: number };
export type TikTokUser = { open_id: string; display_name: string };
/** The user's own TikTok app (its client key, not secret) and the login (#127). */
export type TikTokStatus = {
  client_key: string | null;
  user: TikTokUser | null;
  /** The login may read views and likes of posted clips (#325). */
  stats: boolean;
};

/** Who picks the clips (`pipeline.ai.provider`, #130). */
export const AI_PROVIDERS = ['claude', 'codex', 'local'] as const;
export type AiProvider = (typeof AI_PROVIDERS)[number];

export type ClaudeAuth =
  | { state: 'logged_in'; method: string; subscription: string | null }
  | { state: 'logged_out' }
  | { state: 'unknown'; reason: string };
export type ClaudeStatus =
  | { state: 'not_installed' }
  /** Lacks options the app needs (Codex only). */
  | { state: 'outdated'; path: string; version: string | null }
  | { state: 'installed'; path: string; version: string | null; auth: ClaudeAuth };

export const setupApi = {
  /** How many review decisions the selection learns from (#324). */
  learnedCount: () => invoke<number>('learned_count'),
  learnedForget: () => invoke<null>('learned_forget'),
  /** Bytes the editor's previews take (#299). */
  previewsUsage: () => invoke<number>('previews_usage'),
  /** Delete every editor preview; the bytes freed. */
  previewsDelete: () => invoke<number>('previews_delete'),
  settingsLoad: () => invoke<Settings>('settings_load'),
  settingsSave: (config: Config) => invoke<Settings>('settings_save', { config }),
  /** Remember in the settings that the setup is done (#504). */
  setupFinish: () => invoke<null>('setup_finish'),
  pickFolder: () => invoke<string | null>('pick_folder'),
  /** Every pipeline setting at its default value. */
  settingsDefaults: () => invoke<Config['pipeline']>('settings_defaults'),
  /** Problems of unsaved settings, each with its field path. */
  settingsValidate: (config: Config) => invoke<FieldError[]>('settings_validate', { config }),
  twitchStatus: () => invoke<TwitchUser | null>('twitch_status'),
  twitchLoginStart: () => invoke<TwitchPrompt>('twitch_login_start'),
  twitchLoginWait: () => invoke<TwitchUser>('twitch_login_wait'),
  twitchOpenActivation: (url: string) => invoke<null>('twitch_open_activation', { url }),
  tiktokStatus: () => invoke<TikTokStatus>('tiktok_status'),
  tiktokSetApp: (clientKey: string, clientSecret: string) =>
    invoke<null>('tiktok_set_app', { clientKey, clientSecret }),
  tiktokRemoveApp: () => invoke<null>('tiktok_remove_app'),
  /** Opens TikTok's login in the browser and resolves once the user is back (at most 5 min). */
  /** `withStats`: also ask to read views and likes, which the user's TikTok app must allow (#325). */
  tiktokLogin: (withStats: boolean) => invoke<TikTokUser>('tiktok_login', { withStats }),
  tiktokLogout: () => invoke<null>('tiktok_logout'),
  claudeStatus: () => invoke<ClaudeStatus>('claude_status'),
  claudeLogin: () => invoke<ClaudeStatus>('claude_login'),
  codexStatus: () => invoke<ClaudeStatus>('codex_status'),
  codexLogin: () => invoke<ClaudeStatus>('codex_login'),
  /** The models of the server at `url` on this computer. */
  localModels: (url: string) => invoke<string[]>('local_models', { url }),
};

/** Text for a failed `settings_save`. */
export function saveErrorText(error: unknown): string {
  if (error && typeof error === 'object' && 'kind' in error) {
    const e = error as SaveError;
    return e.kind === 'invalid'
      ? e.problems.map((p) => `${p.path}: ${p.message}`).join('; ')
      : e.message;
  }
  return errorText(error);
}

export type VodStatus = 'open' | 'queued' | 'running' | 'review' | 'done' | 'error';
export type Vod = {
  id: string;
  channel: string;
  title: string;
  /** Stream start, UTC milliseconds. */
  created_at: number | null;
  duration_s: number | null;
  status: VodStatus;
  error: string | null;
  out_dir: string | null;
  updated_at: number;
};
export type VodList = {
  channel: string;
  vods: Vod[];
  live: string[];
  source: 'helix' | 'core' | 'db';
};
export type QueueState =
  | { state: 'idle' }
  | { state: 'running'; vod_id: string; select_only?: boolean }
  | { state: 'stopping'; vod_id: string; select_only?: boolean }
  | { state: 'paused'; reason: string };
export type Job = {
  /** The VOD id, `clip:<slug>` for a Twitch clip or `file:<id>` for an own video (#230). */
  vod_id: string;
  reselect: boolean;
  select_only: boolean;
  clips: number[];
  /** The AI edits the clips as an extra version (ADR 0013). */
  ai_cut: boolean;
  /** A Twitch clip's title (hook and caption). */
  title: string | null;
  /** The user's own video: it gets subtitles (#230) or, with `ai_cut`, is cut by the AI (#473). */
  source_file: string | null;
};
export type JobsSnapshot = {
  state: QueueState;
  /** The job being processed, also while it stops. */
  running?: Job | null;
  pending: Job[];
};
export type VodChange = {
  vod_id: string;
  status: VodStatus;
  error: string | null;
  out_dir: string | null;
  /** Of an AI edit: the VOD keeps the status it had. */
  ai_cut?: boolean;
  /** Of a render of single clips: the VOD keeps the status it had, but may get an error. */
  partial?: boolean;
};
export type StageName =
  | 'list'
  | 'download'
  | 'audio'
  | 'transcribe'
  | 'select'
  | 'facecam'
  | 'render'
  | 'resolve'
  | 'cleanup';
/** A core event as forwarded by the queue (only the fields the UI reads). `clip` is the slug of
 * a Twitch clip's job (#136), instead of `vod`. */
export type CoreEvent = { vod?: string; clip?: string } & (
  | { type: 'stage'; name: StageName; state: 'start' | 'end' | 'skip' }
  | {
      type: 'progress';
      stage: StageName;
      pct: number;
      eta_s?: number | null;
      speed?: number | null;
      unit?: string | null;
    }
  | { type: 'clip_done'; index: number; title: string }
  | { type: 'error'; code: string; msg: string }
  | { type: 'hello' | 'log' | 'usage' | 'selection_ready' | 'vod_done' | 'done' }
);

export const vodsApi = {
  list: () => invoke<VodList>('vods_list'),
  refresh: () => invoke<VodList>('vods_refresh'),
  jobsState: () => invoke<JobsSnapshot>('jobs_state'),
  enqueue: (vodIds: string[], reselect: boolean) =>
    invoke<JobsSnapshot>('jobs_enqueue', { vodIds, reselect }),
  /** Render only these clips (1-based) of a VOD. */
  renderClips: (vodId: string, clips: number[]) =>
    invoke<JobsSnapshot>('jobs_render_clips', { vodId, clips }),
  /** Let the AI edit these clips as an extra version (ADR 0013). */
  aiCut: (vodId: string, clips: number[]) => invoke<JobsSnapshot>('jobs_ai_cut', { vodId, clips }),
  stop: () => invoke<JobsSnapshot>('jobs_stop'),
  resume: () => invoke<JobsSnapshot>('jobs_resume'),
};

/** Queue id of a Twitch clip's job (and `vod_id` of its clips in the gallery). */
export const twitchClipId = (slug: string) => `clip:${slug}`;

/** The queue id a core event belongs to: the VOD id or `clip:<slug>`. */
export const eventJobId = (e: CoreEvent): string | null =>
  e.vod ?? (e.clip ? twitchClipId(e.clip) : null);

/** One of the channel's Twitch clips (#136) and the status of rendering it. */
export type TwitchClip = {
  slug: string;
  channel: string;
  title: string;
  /** When the clip was made, UTC milliseconds. */
  created_at: number | null;
  duration_s: number | null;
  views: number;
  thumbnail: string | null;
  status: Exclude<VodStatus, 'review'>;
  error: string | null;
  out_dir: string | null;
  updated_at: number;
};
export type TwitchClipList = { channel: string; clips: TwitchClip[] };

export const twitchClipsApi = {
  /** Asks Twitch (through the core, takes a few seconds); most viewed first. */
  list: (days: number) => invoke<TwitchClipList>('twitch_clips_list', { days }),
  /** Render these Twitch clips after the jobs already waiting. */
  enqueue: (slugs: string[]) => invoke<JobsSnapshot>('jobs_enqueue_twitch_clips', { slugs }),
};

export type TrayUpdate = {
  labels: { open: string; process: string; stop: string; quit: string };
  tooltip: string;
  canProcess: boolean;
  canStop: boolean;
};

export const trayApi = {
  update: (u: TrayUpdate) => invoke<null>('tray_update', u),
};

export type ScheduleStatus = { legacy_task: boolean; task: boolean; autostart: boolean };

export const scheduleApi = {
  status: () => invoke<ScheduleStatus>('schedule_status'),
};

export const notifyApi = {
  /** Returns whether it was shown (not when `app.notifications` is off). */
  show: (title: string, body: string, view: string) =>
    invoke<boolean>('notify', { title, body, view }),
};

/** A click on a notification asks to open this view. */
export function onNavigate(cb: (view: string) => void): Promise<UnlistenFn> {
  return listen<string>('app://navigate', (e) => cb(e.payload));
}

/** The tray menu's "process open VODs". */
export function onTrayProcess(cb: () => void): Promise<UnlistenFn> {
  return listen('tray://process', () => cb());
}

/** Where a draft stands at TikTok (#127). */
export type DraftStatus =
  | { state: 'processing' }
  | { state: 'in_inbox' }
  | { state: 'posted' }
  | { state: 'failed'; reason: string };
export type UploadProgress = { path: string; sent: number; total: number };
/** A clip file sent to TikTok before, as last known (#127). */
export type TikTokDraft = {
  file: string;
  publish_id: string;
  state: 'processing' | 'in_inbox' | 'posted' | 'failed';
  sent_at: number;
};

/** The numbers of all TikTok videos posted from one clip file (#325). */
export type FileStats = {
  file: string;
  views: number;
  likes: number;
  comments: number;
  shares: number;
};
export type TikTokStats = {
  stats: FileStats[];
  /** Drafts were sent, but the login may not read numbers: connect again. */
  reconnect: boolean;
};

export const tiktokApi = {
  /** Sends a clip from the output folder; resolves with the publish id once TikTok has it. */
  uploadDraft: (path: string) => invoke<string>('tiktok_upload_draft', { path }),
  draftStatus: (publishId: string) => invoke<DraftStatus>('tiktok_draft_status', { publishId }),
  /** The latest draft sent of `path`, or null if it was never sent. */
  draft: (path: string) => invoke<TikTokDraft | null>('tiktok_draft', { path }),
  /** The numbers of posted clips; `refresh` asks TikTok for those older than an hour (#325). */
  stats: (refresh: boolean) => invoke<TikTokStats>('tiktok_stats', { refresh }),
};

export function onTikTokUpload(cb: (p: UploadProgress) => void): Promise<UnlistenFn> {
  return listen<UploadProgress>('tiktok://upload', (e) => cb(e.payload));
}

/** The user's Google project and channel (#561). */
export type YouTubeStatus = {
  client_id: string | null;
  channel: { id: string; title: string } | null;
};
export type YouTubePrivacy = 'private' | 'unlisted' | 'public';
export type YouTubeVideoInfo = {
  title: string;
  description: string;
  privacy: YouTubePrivacy;
  made_for_kids: boolean;
};
/** A clip file uploaded to YouTube before; `privacy` as chosen then. */
export type YouTubeUpload = {
  file: string;
  video_id: string;
  privacy: YouTubePrivacy;
  sent_at: number;
};
export type YouTubePage =
  { page: 'terms' } | { page: 'privacy' } | { page: 'console' } | { page: 'video'; id: string };

export const youtubeApi = {
  status: () => invoke<YouTubeStatus>('youtube_status'),
  setApp: (clientId: string, clientSecret: string) =>
    invoke<null>('youtube_set_app', { clientId, clientSecret }),
  removeApp: () => invoke<null>('youtube_remove_app'),
  /** Opens Google's login in the browser and resolves once the user is back (at most 5 min). */
  login: () => invoke<{ id: string; title: string }>('youtube_login'),
  logout: () => invoke<null>('youtube_logout'),
  /** Uploads a clip from the output folder as a new video; resolves once YouTube has it. */
  upload: (path: string, info: YouTubeVideoInfo) =>
    invoke<YouTubeUpload>('youtube_upload', { path, info }),
  /** The latest upload of `path`, or null. */
  uploaded: (path: string) => invoke<YouTubeUpload | null>('youtube_uploaded', { path }),
  open: (page: YouTubePage) => invoke<null>('youtube_open', { page }),
};

export function onYouTubeUpload(cb: (p: UploadProgress) => void): Promise<UnlistenFn> {
  return listen<UploadProgress>('youtube://upload', (e) => cb(e.payload));
}

export function onJobsState(cb: (s: JobsSnapshot) => void): Promise<UnlistenFn> {
  return listen<JobsSnapshot>('jobs://state', (e) => cb(e.payload));
}

export function onVodChanges(cb: (changes: VodChange[]) => void): Promise<UnlistenFn> {
  return listen<VodChange[]>('jobs://vods', (e) => cb(e.payload));
}

export function onCoreEvents(cb: (batch: CoreEvent[]) => void): Promise<UnlistenFn> {
  return listen<CoreEvent[]>('jobs://events', (e) => cb(e.payload));
}

export type UsageTotals = {
  calls: number;
  input: number;
  cache_write: number;
  cache_read: number;
  output: number;
  cost_usd: number;
  duration_s: number;
};
export type UsageSummary = {
  current_run: UsageTotals | null;
  last_5h: UsageTotals;
  today: UsageTotals;
  last_7_days: UsageTotals;
};

/** Claude usage; without `runId` the backend uses the run in progress, if any. */
export const usageApi = {
  summary: () => invoke<UsageSummary>('usage_summary', { runId: null }),
};

export type LogLevel = 'trace' | 'debug' | 'info' | 'warn' | 'error';
export type LogLine = { file: string; text: string; level: LogLevel | null };
export type LogPage = { lines: LogLine[]; total: number; dir: string | null };

/** Log files of the app and the core. */
export const logsApi = {
  search: (query: string, level: LogLevel | null) =>
    invoke<LogPage>('logs_search', { query, level }),
  /** Asks where to save; `null` when cancelled. */
  exportZip: () => invoke<string | null>('logs_export'),
  openFolder: () => invoke('logs_open_folder'),
};

/** What a clip was made from: a VOD highlight or one of the channel's Twitch clips (#136). */
/** `own_video`: from the user's own video: with subtitles (#230) or cut by the AI (#473). */
export type ClipSource = 'vod' | 'twitch_clip' | 'own_video';

export type ClipItem = {
  /** The VOD id, or `clip:<slug>` for a Twitch clip. */
  vod_id: string;
  source: ClipSource;
  /** Title of its VOD; null for other sources and VODs that are no longer known. */
  vod_title: string | null;
  /** On TikTok, or marked by the user as posted elsewhere (#477). */
  posted: boolean;
  /** 1-based position in the VOD's selection. */
  index: number;
  title: string;
  hook: string;
  caption: string;
  /** Position in the VOD, seconds. */
  start: number;
  end: number;
  clean_file: string | null;
  music_file: string | null;
  /** UTC milliseconds. */
  created_at: number;
  clean_exists: boolean;
  music_exists: boolean;
  /** The version the AI edited (ADR 0013); null without one. */
  ai_file: string | null;
  /** The AI's edit can be changed (#474). */
  ai_plan: boolean;
  resolve_dir: string | null;
  /** The Resolve package also holds a timeline for Premiere. */
  premiere: boolean;
};

/** One part of the AI's edit; the core checks every value again (`ai_cut.parse`). */
export type AiSegment = {
  /** Seconds in the clip. */
  start: number;
  end: number;
  view: 'auto' | 'split' | 'cam' | 'game';
  speed: number;
  hold: number;
  effect: 'none' | 'bw' | 'shake';
  subtitles: boolean;
  /** Heights from 0 (top) to 1; null: the usual place. */
  subtitles_y: number | null;
  hook: boolean;
  hook_y: number | null;
  text: string;
  sound: string;
  zoom: { part: 'cam' | 'game'; x: number; y: number; factor: number } | null;
};
export type AiPlan = { hook: string; caption: string; bleep: number[]; segments: AiSegment[] };

/** A video editor a clip can be opened in (#129). */
export type Editor = 'resolve' | 'premiere';

/** An own video to queue; `prompt` is for the AI, besides the one for all videos (#513). */
export type OwnVideo = { file: string; prompt: string };

/** Finished clips. Video files are played through the asset protocol (output folder only). */
export const clipsApi = {
  list: () => invoke<ClipItem[]>('clips_list'),
  /** A `data:` URL of the frame one second in. */
  /** A frame of a clip as a `data:` URL; `width` in pixels, by default the gallery's 270. */
  thumbnail: (path: string, width?: number) =>
    invoke<string>('clip_thumbnail', { path, width: width ?? null }),
  reveal: (path: string) => invoke('clip_reveal', { path }),
  /** The plan of the AI's last edit of a clip (#474). */
  aiPlan: (vodId: string, index: number) => invoke<AiPlan>('clip_ai_plan', { vodId, index }),
  /** Change that edit: by a wish to the AI, or render the edited plan without it. */
  changeAiEdit: (vodId: string, index: number, change: { wish: string } | { plan: AiPlan }) =>
    invoke<JobsSnapshot>('jobs_ai_change', { vodId, index, ...change }),
  /** Delete clips for good: videos, Resolve package and gallery row (#329); returns how many. */
  delete: (clips: { vod_id: string; index: number }[]) => invoke<number>('clips_delete', { clips }),
  /** Change a clip's caption without rendering it again (#478). */
  setCaption: (vodId: string, index: number, caption: string) =>
    invoke('clip_set_caption', { vodId, index, caption }),
  /** Mark clips as posted or not posted by hand (#477). */
  setPosted: (clips: { vod_id: string; index: number }[], posted: boolean) =>
    invoke('clips_set_posted', { clips, posted }),
  /** The editors installed on this computer. */
  editors: () => invoke<Editor[]>('clip_editors'),
  /** `dir` is the clip's `resolve_dir`. */
  openIn: (editor: Editor, dir: string, vodId: string) =>
    invoke('clip_open_in', { editor, package: dir, vodId }),
  /** Ask for own videos; empty when cancelled. */
  pickOwnVideos: () => invoke<string[]>('own_videos_pick'),
  /** Which of these files are videos; `rejected` names the others (#514). */
  checkOwnVideos: (files: string[]) =>
    invoke<{ videos: string[]; rejected: string[] }>('own_videos_check', { files }),
  /** Queue own videos for subtitles only (#230). `cut`: the AI makes one clip from each video
   * (#473), and `prompt` says what it should make of all of them (#513). */
  addOwnVideos: (videos: OwnVideo[], cut: boolean, prompt = '') =>
    invoke<{ snapshot: JobsSnapshot; added: Job[] }>('jobs_add_own_videos', {
      videos,
      cut,
      prompt,
    }),
};

export type AssetKind = 'music' | 'sfx' | 'overlay' | 'font';
export type AssetFile = {
  kind: AssetKind;
  /** Path inside the kind's folder, with `/`. */
  name: string;
  path: string;
  size: number;
  /** Why the pipeline cannot use the file, if it cannot. */
  problem: string | null;
  /** A font's family name, as `subtitles.font` names it. */
  family: string | null;
};
/** `active_overlay`: the overlay the clips get (`overlay/<name>`); empty when they get none. */
export type AssetsView = { dir: string; active_overlay: string; files: AssetFile[] };

/** The usable files of one kind, for a choice in the review or the clip editor. */
export const assetNames = (view: AssetsView, kind: 'music' | 'sfx'): string[] =>
  view.files.filter((f) => f.kind === kind && !f.problem).map((f) => f.name);

/** File of each usable music track and sound effect, for listening before choosing (#223). */
export const assetPaths = (view: AssetsView): Record<string, string> =>
  Object.fromEntries(
    view.files
      .filter((f) => (f.kind === 'music' || f.kind === 'sfx') && !f.problem)
      .map((f) => [f.name, f.path]),
  );
export type AddReport = {
  added: string[];
  unchanged: string[];
  rejected: { file: string; reason: string }[];
};

export type ReviewWord = { start: number; end: number; word: string };
/** A rectangle in 0–1 of the source frame. */
export type CropRect = { x: number; y: number; w: number; h: number };
export type ClipSegment = {
  /** Seconds in the VOD. */
  start: number;
  end: number;
  /** Missing: automatic. */
  layout?: 'crop' | 'split' | 'fullcam' | 'blur';
  crop?: { facecam?: CropRect; game?: CropRect };
};
/** A layout the last render used (#308): VOD seconds, parameters in 0–1 of the source; without `y`
 * and `h` the full height, without any the settings. */
export type PlanSegment = {
  start: number;
  end: number;
  layout: 'crop' | 'split' | 'fullcam' | 'blur';
  params: Partial<CropRect> & { game?: CropRect };
};
/** What the monitor shows at one moment (#316), for the core's `still`. Times count in the output. */
export type StillRequest = {
  out: number;
  duration: number;
  layout: string;
  /** Layout parameters in 0–1 of the source. */
  params: PlanSegment['params'];
  clip: {
    overlay: string;
    hook_y: number | null;
    hook_start: number | null;
    hook_end: number | null;
    subtitle_y: number | null;
  };
  words: ReviewWord[];
};

export const DISCARD_REASONS = [
  'boring',
  'no_context',
  'no_payoff',
  'too_long',
  'too_short',
  'unwanted',
] as const;
export type DiscardReason = (typeof DISCARD_REASONS)[number];

/** One selected clip in the review before rendering (#33); times in seconds of the VOD. */
export type ReviewClip = {
  start: number;
  end: number;
  title: string;
  hook: string;
  caption: string;
  reason: string;
  /** Name in the music folder; empty for none. */
  music: string;
  /** "No music" chosen on purpose (#223); otherwise an empty `music` is automatic. */
  no_music?: boolean;
  /** Loudness of the music in this clip (#260); null or missing takes `audio.music_lufs`. */
  music_lufs?: number | null;
  /** Second of the track the music starts at (#314); null is its beginning. */
  music_offset?: number | null;
  /** `at`: seconds after the clip start. */
  sfx: { file: string; at: number }[];
  words: ReviewWord[];
  /** The subtitles were edited; otherwise they come from the transcript. */
  words_edited: boolean;
  /** Length after jump cuts as planned at the selection (#124); null without cuts. */
  cut_seconds?: number | null;
  /** Length of the Twitch clip this clip comes from (#237); read only. */
  source_seconds?: number | null;
  /** Discarded in the review (#169): kept in the selection, not rendered. */
  discarded?: boolean;
  /** Why, if the user said so (#475). */
  discard_reason?: DiscardReason | null;
  /** The app discarded it: the moment was already made from a Twitch clip (#328). False once taken
   * back; missing or null: not looked at. */
  duplicate?: boolean | null;
  /** Ranges cut out by hand (#261), `[start, end]` in VOD seconds. */
  removed?: [number, number][];
  /** The kept parts with an optional layout each, in time order (#306); empty: not edited. `start`,
   * `end` and `removed` are derived from them. */
  segments?: ClipSegment[];
  /** Pause cuts were decided in the editor: the segments are taken as they are. */
  cuts_decided?: boolean;
  /** Ranges the core leaves out by itself (#308); read-only. */
  pause_cuts?: [number, number][];
  /** The layouts of the last render (#308); read-only, empty before it. */
  layout_plan?: PlanSegment[];
  /** Centre of the hook moved by hand (#225), in px of the 1920 px frame; null follows the seam. */
  hook_y?: number | null;
  /** When the hook shows (#313), in seconds of the finished clip; null is its start or end. */
  hook_start?: number | null;
  hook_end?: number | null;
  /** Centre of the subtitles moved by hand (#225); null takes `subtitles.y`. */
  subtitle_y?: number | null;
  /** Numbers (from 1) of the clips this one was combined from (#555); read only. */
  combined_from?: number[];
};

/** A part of a VOD the user already made from a Twitch clip (#328), in seconds of the VOD. */
export type TwitchMoment = { title: string; start: number; end: number };

export const reviewApi = {
  load: (vodId: string) => invoke<ReviewClip[]>('review_load', { vodId }),
  save: (vodId: string, clips: ReviewClip[]) => invoke('review_save', { vodId, clips }),
  /** Combine clips (numbers from 1) into a new one at the end (#555); its number. */
  combine: (vodId: string, numbers: number[]) =>
    invoke<number>('review_combine', { vodId, numbers }),
  /** Take a combined clip apart: its clips come back and it is set aside. */
  split: (vodId: string, number: number) => invoke<null>('review_split', { vodId, number }),
  twitchMoments: (vodId: string) => invoke<TwitchMoment[]>('review_twitch_moments', { vodId }),
  /** Where to play clip `number` (1-based) from (#169); may download a 480p section first. */
  preview: (vodId: string, number: number, start: number, end: number) =>
    invoke<ClipPreview>('review_preview', { vodId, number, start, end }),
  /** The editor's proxy of clip `number` for `start`–`end` (#298): made for quick seeking, from
   * the local video or a 480p section downloaded first. */
  proxy: (vodId: string, number: number, start: number, end: number) =>
    invoke<ClipPreview>('review_proxy', { vodId, number, start, end }),
  /** The frame at VOD second `at` as the render makes it (#316), as a data URL; needs the proxy. */
  still: (vodId: string, number: number, at: number, request: StillRequest) =>
    invoke<string>('review_still', { vodId, number, at, request }),
  /** Chat messages per second from `from` (whole seconds) to `to` (#304). */
  chatActivity: (vodId: string, from: number, to: number) =>
    invoke<number[]>('review_chat_activity', { vodId, from, to }),
};

/** A font installed on the computer (#162). */
export type InstalledFont = { family: string; path: string };

/** Fonts installed on the computer, one per family, sorted. */
export const fontsApi = {
  installed: () => invoke<InstalledFont[]>('fonts_installed'),
};

/** A short video whose style the clips should follow (#167); only its profile is stored. */
export type Reference = {
  /** The video's file name. */
  name: string;
  note: string;
  profile: {
    duration_s: number;
    cuts_per_minute: number;
    words_per_minute: number;
    /** The words of the first seconds; empty without speech. */
    hook: string;
    text: string;
  };
};

/** Style references; every change returns the new list. */
export const referencesApi = {
  list: () => invoke<Reference[]>('references_list'),
  /** Video picker; null when cancelled. */
  pick: () => invoke<string | null>('references_pick'),
  /** Analyse a video on this computer; takes a while. */
  add: (path: string) => invoke<Reference[]>('references_add', { path }),
  note: (name: string, note: string) => invoke<Reference[]>('references_note', { name, note }),
  remove: (name: string) => invoke<Reference[]>('references_remove', { name }),
};

/** A file to play and the clip's seconds in it. */
export type ClipPreview = { file: string; start: number; end: number };

/** Music, sound effects, overlay and fonts in the app's assets folder (always copies). */
export const assetsApi = {
  list: () => invoke<AssetsView>('assets_list'),
  add: (kind: AssetKind, paths: string[]) => invoke<AddReport>('assets_add', { kind, paths }),
  /** File picker for a kind; empty when cancelled. */
  pick: (kind: AssetKind) => invoke<string[]>('assets_pick', { kind }),
  /** Use this overlay in the clips and turn the overlay on (#220). */
  useOverlay: (name: string) => invoke('assets_use_overlay', { name }),
  remove: (kind: AssetKind, name: string) => invoke('assets_remove', { kind, name }),
  /** Delete a folder inside the kind's folder with its files (#161). */
  removeFolder: (kind: AssetKind, folder: string) =>
    invoke('assets_remove_folder', { kind, folder }),
  openFolder: (kind: AssetKind) => invoke('assets_open_folder', { kind }),
};
