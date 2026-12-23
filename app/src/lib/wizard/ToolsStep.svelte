<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';

  import { api, errorText, type FfmpegProblem, type ToolsStatus } from '../api';
  import { formatBytes } from '../format';
  import { i18n, t } from '../i18n/index.svelte';
  import type { MessageKey } from '../i18n/messages';
  import Loading from '../components/Loading.svelte';
  import Check from './Check.svelte';
  import { downloads } from './downloads.svelte';
  import Progress from './Progress.svelte';

  let { ready = $bindable(false), busy = $bindable(false) }: { ready?: boolean; busy?: boolean } =
    $props();

  const linux = navigator.userAgent.includes('Linux');

  let status = $state<ToolsStatus | null>(null);
  let useSystem = $state(true);
  let statusError = $state('');

  const { tools, model } = downloads;
  const error = $derived(statusError || tools.error);
  const modelLabel = $derived(
    model.progress
      ? t('wizard.tools.whisper_name', { model: model.progress.model })
      : t('wizard.tools.whisper'),
  );

  const systemFfmpeg = $derived(
    status && 'Ok' in status.system_ffmpeg ? status.system_ffmpeg.Ok : null,
  );
  // A download may end at any time, also while the status is being asked for (#333). It counts only
  // for the same folder: the data folder can be changed two steps earlier.
  const shown = $derived(
    (status?.tools ?? []).map((tool) => {
      const after = tools.result?.dir === status?.dir ? tools.result?.tools : undefined;
      return after?.find((a) => a.id === tool.id && a.installed) ?? tool;
    }),
  );
  const needed = $derived(
    shown.filter((tool) => !(tool.id === 'ffmpeg' && systemFfmpeg && useSystem)),
  );
  const missing = $derived(needed.filter((tool) => !tool.installed));
  const download = $derived(missing.reduce((sum, tool) => sum + tool.size, 0));
  // Where there is no ffmpeg to download (macOS), the installed one has to do.
  const ffmpegDownload = $derived(status?.tools.some((tool) => tool.id === 'ffmpeg') ?? false);
  const ffmpegProblem = $derived(
    status && 'Err' in status.system_ffmpeg && !ffmpegDownload ? status.system_ffmpeg.Err : null,
  );

  $effect(() => {
    ready = status != null && missing.length === 0 && !ffmpegProblem;
  });

  // After the wizard has reset it for the new step: the download may already run (#333)
  $effect(() => {
    const running = tools.running;
    void tick().then(() => (busy = running));
    if (!running && tools.error) void untrack(refresh); // some may be in place
  });

  function problemText(problem: FfmpegProblem): string {
    switch (problem.reason) {
      case 'not_found':
        return t('wizard.tools.ffmpeg.not_found');
      case 'too_old':
        return t('wizard.tools.ffmpeg.too_old', { version: problem.version });
      case 'missing_filters':
        return t('wizard.tools.ffmpeg.missing_filters', { filters: problem.filters.join(', ') });
    }
  }

  async function refresh() {
    statusError = '';
    try {
      status = await api.toolsStatus();
    } catch (e) {
      statusError = errorText(e);
    }
  }

  async function install() {
    await downloads.installTools(Boolean(systemFfmpeg && useSystem));
  }

  function name(id: string): string {
    return t(`wizard.tools.name.${id}` as MessageKey);
  }

  /** The model starts after the runtime; here for a setup that was closed in between. */
  async function resumeModel() {
    if (model.state !== 'idle') return;
    const runtime = await api.runtimeStatus().catch(() => null);
    if (runtime?.state === 'ready') await downloads.fetchModel();
  }

  onMount(() => {
    void resumeModel();
    void refresh();
  });
</script>

<p class="text-fg-muted mb-4 text-sm">{t('wizard.tools.intro')}</p>
{#if !status && !error}
  <Loading label={t('wizard.checking')} />
{/if}
{#if status}
  <ul class="mb-4 flex flex-col gap-2">
    {#each shown as tool (tool.id)}
      {#if !(tool.id === 'ffmpeg' && systemFfmpeg && useSystem)}
        <Check
          ok={tool.installed}
          label={`${name(tool.id)} ${tool.version}`}
          detail={tool.installed
            ? t('wizard.tools.installed')
            : formatBytes(tool.size, i18n.locale)}
        />
      {/if}
    {/each}
    {#if systemFfmpeg && !ffmpegDownload}
      <Check ok label={`${name('ffmpeg')} ${systemFfmpeg}`} detail={t('wizard.tools.system')} />
    {/if}
  </ul>
  {#if ffmpegProblem}
    <div role="alert" class="text-danger mb-4 text-sm">
      <p>{problemText(ffmpegProblem)}</p>
      <p class="text-fg-muted mt-1">
        {#if linux}
          {t('wizard.tools.ffmpeg.install_linux')}
          <code class="whitespace-nowrap">sudo apt install ffmpeg</code>
        {:else}
          {t('wizard.tools.ffmpeg.install')}
          <code class="whitespace-nowrap">brew install ffmpeg-full</code>
        {/if}
      </p>
    </div>
  {/if}
  {#if systemFfmpeg && ffmpegDownload}
    <label class="text-fg mb-4 flex items-center gap-2 text-sm">
      <input
        type="checkbox"
        bind:checked={useSystem}
        disabled={tools.running}
        class="accent-accent"
      />
      {t('wizard.tools.system_ffmpeg', { version: systemFfmpeg })}
    </label>
  {/if}
{/if}
{#if tools.running}
  <Progress
    label={tools.progress ? name(tools.progress.id) : t('wizard.starting')}
    pct={tools.progress?.pct ?? null}
  />
{:else}
  {#if error}
    <p role="alert" class="text-danger mb-3 text-sm break-words">{error}</p>
  {/if}
  {#if status && missing.length > 0}
    <button type="button" class="btn-primary" onclick={install}>
      {t('wizard.tools.install', { size: formatBytes(download, i18n.locale) })}
    </button>
  {:else if (!status && error) || ffmpegProblem}
    <button type="button" class="btn-secondary" onclick={refresh}>{t('wizard.retry')}</button>
  {/if}
{/if}
{#if model.state !== 'idle'}
  <div class="mt-6">
    {#if model.state === 'running'}
      <Progress label={modelLabel} pct={model.progress?.pct ?? null} />
      <p class="text-fg-muted mt-2 text-xs">{t('wizard.tools.whisper.background')}</p>
    {:else}
      <ul>
        <Check
          ok={model.state === 'done'}
          label={modelLabel}
          detail={model.state === 'done'
            ? t('wizard.tools.installed')
            : t('wizard.tools.whisper.failed', { error: model.error })}
        />
      </ul>
      {#if model.state === 'failed'}
        <button type="button" class="btn-secondary mt-2" onclick={() => downloads.fetchModel()}>
          {t('wizard.tools.whisper.retry')}
        </button>
      {/if}
    {/if}
  </div>
{/if}
