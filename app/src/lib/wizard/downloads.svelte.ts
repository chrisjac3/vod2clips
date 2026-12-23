// Downloads that go on while the user is at another step of the setup (#333): the tools next to
// the Python runtime, then the Whisper model.
import {
  api,
  errorText,
  onModelProgress,
  onToolProgress,
  type ModelProgress,
  type ToolProgress,
  type ToolsStatus,
} from '../api';

const tools = $state({ running: false, progress: null as ToolProgress | null, error: '' });
const model = $state({
  state: 'idle' as 'idle' | 'running' | 'done' | 'failed',
  progress: null as ModelProgress | null,
  error: '',
});
let toolsRun: Promise<ToolsStatus | null> | null = null;

async function runTools(useSystemFfmpeg: boolean): Promise<ToolsStatus | null> {
  Object.assign(tools, { running: true, progress: null, error: '' });
  let stop = () => {};
  try {
    stop = await onToolProgress((p) => (tools.progress = p));
    return await api.toolsInstall(useSystemFfmpeg);
  } catch (e) {
    tools.error = errorText(e);
    return null;
  } finally {
    stop();
    tools.running = false;
    toolsRun = null;
  }
}

export const downloads = {
  tools,
  model,
  /** The running tools download; it resolves to what is installed, or null after an error. */
  get toolsRun() {
    return toolsRun;
  },
  /** Download the missing tools, or join the download that already runs. */
  installTools(useSystemFfmpeg: boolean): Promise<ToolsStatus | null> {
    toolsRun ??= runTools(useSystemFfmpeg);
    return toolsRun;
  },
  /** As the tools step would with its defaults: an ffmpeg on this computer is used if it can be. */
  async installMissingTools() {
    try {
      const { tools: all, system_ffmpeg } = await api.toolsStatus();
      const useSystem = 'Ok' in system_ffmpeg;
      if (all.some((tool) => !tool.installed && !(useSystem && tool.id === 'ffmpeg')))
        await this.installTools(useSystem);
    } catch {
      // The tools step asks again and shows the error.
    }
  },
  /** Fetch the Whisper model; needs the runtime. Without it the first VOD downloads the model. */
  async fetchModel() {
    if (model.state === 'running') return;
    Object.assign(model, { state: 'running', progress: null, error: '' });
    let stop = () => {};
    try {
      stop = await onModelProgress((p) => (model.progress = p));
      await api.whisperModelFetch();
      model.state = 'done';
    } catch (e) {
      model.error = errorText(e);
      model.state = 'failed';
    } finally {
      stop();
    }
  },
};
