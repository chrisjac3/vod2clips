// Fake backend for `pnpm dev` in a plain browser (no Tauri), so the UI can be developed and
// screenshotted without installing anything. Never part of a release build (see main.ts).
// `?step=<wizard step>` opens the wizard at that step; `?state=busy` shows an install running.
import { emit } from '@tauri-apps/api/event';
import { mockIPC } from '@tauri-apps/api/mocks';

import { STEPS, type Step, wizard } from './lib/wizard/state.svelte';

const GB = 1024 ** 3;
const MB = 1024 ** 2;
const params = new URLSearchParams(location.search);
const busy = params.get('state') === 'busy';

const tools = (installed: boolean) => [
  { id: 'ffmpeg', version: '9.1', size: 114 * MB, installed },
  { id: 'twitch-downloader', version: '1.56.6', size: 38 * MB, installed },
  { id: 'yunet', version: '2023mar', size: 227 * 1024, installed },
  { id: 'rnnoise', version: 'cb-2018-08-28', size: 293 * 1024, installed },
];

export function installDevMocks() {
  mockIPC(
    (cmd) => {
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
        default:
          return Promise.reject(`${cmd} is not mocked`);
      }
    },
    { shouldMockEvents: true },
  );

  const step = params.get('step');
  if (step && (STEPS as readonly string[]).includes(step)) {
    wizard.restart();
    wizard.go(step as Step);
  }
  if (busy) {
    // Click the step's install button once it is rendered.
    const timer = setInterval(() => {
      const button = document.querySelector<HTMLButtonElement>('main .btn-primary:not(footer *)');
      if (button) {
        clearInterval(timer);
        button.click();
      }
    }, 50);
  }
}
