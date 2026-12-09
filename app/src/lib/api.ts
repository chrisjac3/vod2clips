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
