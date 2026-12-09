<script lang="ts">
  import { onMount } from 'svelte';

  import { errorText, setupApi, type ClaudeStatus } from '../api';
  import { t } from '../i18n/index.svelte';
  import Check from './Check.svelte';

  let { ready = $bindable(false), busy = $bindable(false) }: { ready?: boolean; busy?: boolean } =
    $props();

  let status = $state<ClaudeStatus | null>(null);
  let error = $state('');

  async function run(action: () => Promise<ClaudeStatus>) {
    error = '';
    busy = true;
    try {
      status = await action();
      ready = status.state === 'installed' && status.auth.state === 'logged_in';
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  const refresh = () => run(setupApi.claudeStatus);
  onMount(refresh);
</script>

<p class="text-fg-muted mb-4 text-sm">{t('wizard.claude.intro')}</p>
{#if status?.state === 'not_installed'}
  <ul class="mb-4 flex flex-col gap-2">
    <Check ok={false} label={t('wizard.claude.missing')} detail={t('wizard.claude.install_hint')} />
  </ul>
  <button type="button" class="btn-secondary" disabled={busy} onclick={refresh}>
    {t('wizard.claude.recheck')}
  </button>
{:else if status?.state === 'installed'}
  {@const auth = status.auth}
  <ul class="mb-4 flex flex-col gap-2">
    <Check
      ok={true}
      label={t('wizard.claude.found', { version: status.version ?? '?' })}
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
      <button
        type="button"
        class="btn-primary"
        disabled={busy}
        onclick={() => run(setupApi.claudeLogin)}
      >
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
