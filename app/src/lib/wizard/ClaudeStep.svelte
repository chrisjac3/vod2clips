<script lang="ts">
  // Which AI picks the clips, and whether it is ready (#130). Claude Code is the preselection.
  import { onMount } from 'svelte';

  import {
    AI_PROVIDERS,
    errorText,
    saveErrorText,
    setupApi,
    type AiProvider,
    type ClaudeStatus,
  } from '../api';
  import { t } from '../i18n/index.svelte';
  import Check from './Check.svelte';

  let { ready = $bindable(false), busy = $bindable(false) }: { ready?: boolean; busy?: boolean } =
    $props();

  let provider = $state<AiProvider>('claude');
  let url = $state('http://localhost:11434/v1');
  let model = $state('');
  /** Models of the local server; null until it answered. */
  let models = $state<string[] | null>(null);
  let status = $state<ClaudeStatus | null>(null);
  let error = $state('');
  const name = $derived(provider === 'codex' ? 'Codex' : 'Claude Code');

  async function run(action: () => Promise<void>) {
    error = '';
    ready = false;
    busy = true;
    try {
      await action();
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  /** Stores the choice; false with the reason in `error` when it was refused. */
  async function save(change: Record<string, string>): Promise<boolean> {
    try {
      const { config } = await setupApi.settingsLoad();
      config.pipeline['ai'] = { ...(config.pipeline['ai'] as object | undefined), ...change };
      await setupApi.settingsSave(config);
      return true;
    } catch (e) {
      error = saveErrorText(e);
      return false;
    }
  }

  async function show(action: () => Promise<ClaudeStatus>) {
    status = await action();
    ready = status.state === 'installed' && status.auth.state === 'logged_in';
  }

  async function check() {
    if (provider === 'local') {
      models = null;
      models = await setupApi.localModels(url);
      if (!models.includes(model)) model = '';
      ready = model !== '' && (await save({ provider, local_url: url, local_model: model }));
    } else {
      await show(provider === 'codex' ? setupApi.codexStatus : setupApi.claudeStatus);
    }
  }

  const refresh = () => run(check);
  const login = () =>
    run(() => show(provider === 'codex' ? setupApi.codexLogin : setupApi.claudeLogin));

  // A local model is only stored once it is chosen; until then the AI from before stays.
  const choose = () =>
    run(async () => {
      status = null;
      if (provider === 'local' || (await save({ provider }))) await check();
    });

  const chooseModel = () =>
    run(async () => {
      ready = model !== '' && (await save({ provider, local_url: url, local_model: model }));
    });

  onMount(() =>
    run(async () => {
      const { config } = await setupApi.settingsLoad();
      const ai = (config.pipeline['ai'] ?? {}) as Record<string, string | undefined>;
      provider = AI_PROVIDERS.find((p) => p === ai['provider']) ?? 'claude';
      url = ai['local_url'] || url;
      model = ai['local_model'] ?? '';
      await check();
    }),
  );
</script>

<p class="text-fg-muted mb-4 text-sm">{t('wizard.claude.intro')}</p>
<fieldset class="mb-4" disabled={busy}>
  <legend class="text-fg mb-2 text-sm font-medium">{t('wizard.claude.question')}</legend>
  <div class="flex flex-col gap-2">
    {#each AI_PROVIDERS as value (value)}
      <label class="text-fg flex items-center gap-2 text-sm">
        <input type="radio" name="ai-provider" {value} bind:group={provider} onchange={choose} />
        {t(`settings.pipeline.ai.provider.option.${value}`)}
      </label>
    {/each}
  </div>
</fieldset>
{#if provider !== 'local'}
  <p class="text-fg-muted mb-3 text-sm">{t('wizard.claude.cli_hint', { name })}</p>
{/if}
{#if provider === 'local'}
  <p class="text-fg-muted mb-3 text-sm">{t('wizard.claude.local_hint')}</p>
  <label class="text-fg mb-1 block text-sm" for="ai-url">
    {t('settings.pipeline.ai.local_url')}
  </label>
  <div class="mb-4 flex gap-2">
    <input id="ai-url" type="text" class="input w-80" disabled={busy} bind:value={url} />
    <button type="button" class="btn-secondary" disabled={busy} onclick={refresh}>
      {t('wizard.claude.recheck')}
    </button>
  </div>
  {#if models?.length}
    <label class="text-fg mb-1 block text-sm" for="ai-model">
      {t('settings.pipeline.ai.local_model')}
    </label>
    <select
      id="ai-model"
      class="input w-80"
      disabled={busy}
      bind:value={model}
      onchange={chooseModel}
    >
      <option value="">{t('wizard.claude.choose_model')}</option>
      {#each models as option (option)}
        <option value={option}>{option}</option>
      {/each}
    </select>
  {:else if models}
    <ul><Check ok={false} label={t('wizard.claude.no_models')} /></ul>
  {/if}
{:else if status?.state === 'not_installed' || status?.state === 'outdated'}
  <ul class="mb-4 flex flex-col gap-2">
    {#if status.state === 'outdated'}
      <Check
        ok={false}
        label={t('wizard.claude.outdated', { name, version: status.version ?? '?' })}
        detail={status.path}
      />
    {:else}
      <Check
        ok={false}
        label={t('wizard.claude.missing', { name })}
        detail={t('wizard.claude.install_hint', { name })}
      />
    {/if}
  </ul>
  <button type="button" class="btn-secondary" disabled={busy} onclick={refresh}>
    {t('wizard.claude.recheck')}
  </button>
{:else if status?.state === 'installed'}
  {const auth = $derived(status.auth)}
  <ul class="mb-4 flex flex-col gap-2">
    <Check
      ok={true}
      label={t('wizard.claude.found', { name, version: status.version ?? '?' })}
      detail={status.path}
    />
    {#if auth.state === 'logged_in'}
      <Check
        ok={true}
        label={t('wizard.claude.logged_in')}
        detail={[auth.method, auth.subscription].filter(Boolean).join(' · ')}
      />
    {:else if auth.state === 'logged_out'}
      <Check ok={false} label={t('wizard.claude.logged_out')} />
    {:else}
      <Check ok={null} label={t('wizard.claude.unknown')} detail={auth.reason} />
    {/if}
  </ul>
  {#if auth.state !== 'logged_in'}
    <div class="flex gap-2">
      <button type="button" class="btn-primary" disabled={busy} onclick={login}>
        {busy ? t('wizard.claude.login_running') : t('wizard.claude.login')}
      </button>
      <button type="button" class="btn-secondary" disabled={busy} onclick={refresh}>
        {t('wizard.claude.recheck')}
      </button>
    </div>
  {/if}
{:else if !error}
  <p class="text-fg-muted text-sm" aria-live="polite">{t('wizard.checking')}</p>
{/if}
{#if error}
  <p role="alert" class="text-danger mt-3 text-sm break-words">{error}</p>
{/if}
