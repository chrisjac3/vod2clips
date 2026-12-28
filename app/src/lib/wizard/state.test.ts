import { beforeEach, describe, expect, it, vi } from 'vitest';

const app: Record<string, unknown> = {};
let channel = '';
let exists = true;
const finish = vi.fn(() => Promise.resolve(null));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string) => {
    if (cmd === 'setup_finish') return finish();
    if (cmd === 'settings_load')
      return Promise.resolve({ config: { app, pipeline: { channel } }, exists });
    return Promise.reject(`unexpected command ${cmd}`);
  }),
}));

/** The wizard's state as after an app start. */
async function start() {
  vi.resetModules();
  const { wizard } = await import('./state.svelte');
  const known = wizard.checked;
  await wizard.check();
  expect(wizard.checked).toBe(true);
  return { wizard, known };
}

beforeEach(() => {
  localStorage.clear();
  finish.mockClear();
  delete app['setup_done'];
  channel = '';
  exists = true;
});

describe('the wizard at app start (#504)', () => {
  it('stays closed when only the local storage was lost', async () => {
    app['setup_done'] = true;
    const { wizard, known } = await start();
    expect(known).toBe(false); // the wizard must not flash up
    expect(wizard.finished).toBe(true);
  });

  it('knows a setup from before the settings remembered it', async () => {
    channel = 'examplechannel';
    expect((await start()).wizard.finished).toBe(true);
    expect(finish).toHaveBeenCalled();
  });

  it('writes down a setup finished in an earlier version', async () => {
    localStorage.setItem(
      'vod2clips.wizard',
      JSON.stringify({ step: 'output', states: {}, finished: true }),
    );
    const { known } = await start();
    expect(known).toBe(true);
    expect(finish).toHaveBeenCalled();
  });

  it('opens on a fresh install and resumes an unfinished setup', async () => {
    exists = false;
    const first = (await start()).wizard;
    expect(first.finished).toBe(false);
    first.go('claude');
    exists = true;
    channel = 'examplechannel'; // the Twitch step saved it
    const { wizard } = await start();
    expect([wizard.finished, wizard.step]).toEqual([false, 'claude']);
    expect(finish).not.toHaveBeenCalled();
  });

  it('does not come back when it was opened again and the app was closed in it', async () => {
    app['setup_done'] = true;
    (await start()).wizard.restart();
    expect((await start()).wizard.finished).toBe(true);
  });
});
