// Fake backend for `pnpm dev` in a plain browser (no Tauri), so the UI can be developed and
// screenshotted without installing anything. Never part of a release build (see main.ts).
// `?step=<wizard step>` opens the wizard at that step; `?state=busy` shows an install running.
// `?view=<view>` opens a view with the wizard closed.
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';

import { nav, type View } from './lib/nav.svelte';
import { STEPS, type Step, wizard } from './lib/wizard/state.svelte';

const GB = 1024 ** 3;
const MB = 1024 ** 2;
const params = new URLSearchParams(location.search);
const busy = params.get('state') === 'busy';

const DAY = 86_400_000;
const titles = [
  'Ranked bis Diamant – heute klappt es',
  'Community-Abend mit Zuschauerrunden',
  'Neues Update angespielt',
  'Chill-Stream am Sonntag',
  'Turnier-Qualifikation',
  'Speedrun-Versuche',
];
const statuses = ['open', 'running', 'queued', 'done', 'error', 'done'];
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
const running = {
  state: { state: 'running', vod_id: vods[1]?.id },
  pending: [{ vod_id: vods[2]?.id, reselect: false }],
};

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

export function installDevMocks() {
  mockIPC(
    (cmd, args) => {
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
          return { state: 'missing', cuda: true, root: '' };
        case 'runtime_install':
          void emit('runtime://progress', { step: 'sync_packages', pct: null });
          return new Promise(() => {}); // stays busy for the screenshot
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
              app: { locale: '', output_dir: '', data_dir: '' },
              pipeline: { channel: '' },
            },
            problems: [],
            exists: true,
            path: '',
            output_dir: String.raw`C:\Users\Demo\Videos\VOD2Clips`,
          };
        case 'pick_folder':
          return String.raw`D:\Streams\TikTok`;
        case 'import_installation':
          return {
            settings: null,
            report: {
              copied: Array.from({ length: 284 }, String),
              unchanged: [],
              conflicts: [],
              skipped: [{ path: 'assets/musik/.youtube_archiv.txt', reason: 'hidden file' }],
              done_vods: Array.from({ length: 11 }, String),
              prompt: null,
              config_problems: [],
              scheduled_task: true,
            },
          };
        case 'twitch_status':
          return null;
        case 'twitch_login_start':
          return {
            user_code: 'WDJB-MJHT',
            verification_uri: 'https://www.twitch.tv/activate',
            expires_in_s: 1800,
          };
        case 'twitch_open_activation':
          return null;
        case 'twitch_login_wait':
          return new Promise(() => {});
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
        case 'jobs_state':
          return params.get('state') === 'idle'
            ? { state: { state: 'idle' }, pending: [] }
            : running;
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
    },
    { shouldMockEvents: true },
  );

  const view = params.get('view');
  if (view) {
    wizard.dismiss();
    nav.go(view as View);
    // The running VOD's progress, as the queue would send it.
    setTimeout(() => {
      void emit('jobs://events', [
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
