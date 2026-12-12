<script lang="ts">
  import { onMount } from 'svelte';

  import {
    api,
    errorText,
    onToolProgress,
    type FfmpegProblem,
    type ToolProgress,
    type ToolsStatus,
  } from '../api';
  import { formatBytes } from '../format';
  import { i18n, t } from '../i18n/index.svelte';
  import type { MessageKey } from '../i18n/messages';
  import Loading from '../components/Loading.svelte';
  import Check from './Check.svelte';
  import Progress from './Progress.svelte';

  let { ready = $bindable(false), busy = $bindable(false) }: { ready?: boolean; busy?: boolean } =
    $props();

  const linux = navigator.userAgent.includes('Linux');

  let status = $state<ToolsStatus | null>(null);
  let useSystem = $state(true);
  let progress = $state<ToolProgress | null>(null);
  let error = $state('');

  const systemFfmpeg = $derived(
    status && 'Ok' in status.system_ffmpeg ? status.system_ffmpeg.Ok : null,
  );
  const needed = $derived(
    (status?.tools ?? []).filter((tool) => !(tool.id === 'ffmpeg' && systemFfmpeg && useSystem)),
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
    error = '';
    try {
      status = await api.toolsStatus();
    } catch (e) {
      error = errorText(e);
    }
  }

  async function install() {
    busy = true;
    error = '';
    const stop = await onToolProgress((p) => (progress = p));
    try {
      const after = await api.toolsInstall(Boolean(systemFfmpeg && useSystem));
      // The install reports only the tools it handled; keep the others from before.
      status = {
        ...after,
        tools: (status?.tools ?? []).map(
          (tool) => after.tools.find((a) => a.id === tool.id) ?? tool,
        ),
      };
    } catch (e) {
      error = errorText(e);
    } finally {
      stop();
      busy = false;
      progress = null;
    }
  }

  function name(id: string): string {
    return t(`wizard.tools.name.${id}` as MessageKey);
  }

  onMount(refresh);
</script>

<p class="text-fg-muted mb-4 text-sm">{t('wizard.tools.intro')}</p>
{#if !status && !error}
  <Loading label={t('wizard.checking')} />
{/if}
{#if status}
  <ul class="mb-4 flex flex-col gap-2">
    {#each status.tools as tool (tool.id)}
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
      <input type="checkbox" bind:checked={useSystem} disabled={busy} class="accent-accent" />
      {t('wizard.tools.system_ffmpeg', { version: systemFfmpeg })}
    </label>
  {/if}
{/if}
{#if busy}
  <Progress
    label={progress ? name(progress.id) : t('wizard.starting')}
    pct={progress?.pct ?? null}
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
