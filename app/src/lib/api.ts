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

export const api = {
  systemCheck: () => invoke<SystemCheck>('system_check'),
  runtimeStatus: () => invoke<RuntimeInfo>('runtime_status'),
  runtimeInstall: (repair: boolean) => invoke<RuntimeInfo>('runtime_install', { repair }),
  toolsStatus: () => invoke<ToolsStatus>('tools_status'),
  toolsInstall: (useSystemFfmpeg: boolean) =>
    invoke<ToolsStatus>('tools_install', { useSystemFfmpeg }),
};

export function onRuntimeProgress(cb: (p: RuntimeProgress) => void): Promise<UnlistenFn> {
  return listen<RuntimeProgress>('runtime://progress', (e) => cb(e.payload));
}

export function onToolProgress(cb: (p: ToolProgress) => void): Promise<UnlistenFn> {
  return listen<ToolProgress>('tools://progress', (e) => cb(e.payload));
}

/** The message of a rejected command (commands reject with a string). */
export function errorText(error: unknown): string {
  return typeof error === 'string' ? error : error instanceof Error ? error.message : String(error);
}

export type FieldError = { path: string; message: string };
// The settings document is owned by the Rust backend; the UI edits a few known fields.
export type Config = {
  schema_version: number;
  app: { locale: string; output_dir: string; [key: string]: unknown };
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

export type ClaudeAuth =
  | { state: 'logged_in'; method: string; subscription: string | null }
  | { state: 'logged_out' }
  | { state: 'unknown'; reason: string };
export type ClaudeStatus =
  | { state: 'not_installed' }
  | { state: 'installed'; path: string; version: string | null; auth: ClaudeAuth };

export type ImportReport = {
  copied: string[];
  unchanged: string[];
  conflicts: string[];
  skipped: { path: string; reason: string }[];
  done_vods: string[];
  prompt: string | null;
  config_problems: FieldError[];
  scheduled_task: boolean;
};

export const setupApi = {
  settingsLoad: () => invoke<Settings>('settings_load'),
  settingsSave: (config: Config) => invoke<Settings>('settings_save', { config }),
  pickFolder: () => invoke<string | null>('pick_folder'),
  importInstallation: (path: string) =>
    invoke<{ settings: Settings; report: ImportReport; saved: boolean }>('import_installation', {
      path,
    }),
  twitchStatus: () => invoke<TwitchUser | null>('twitch_status'),
  twitchLoginStart: () => invoke<TwitchPrompt>('twitch_login_start'),
  twitchLoginWait: () => invoke<TwitchUser>('twitch_login_wait'),
  twitchOpenActivation: (url: string) => invoke<null>('twitch_open_activation', { url }),
  claudeStatus: () => invoke<ClaudeStatus>('claude_status'),
  claudeLogin: () => invoke<ClaudeStatus>('claude_login'),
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
