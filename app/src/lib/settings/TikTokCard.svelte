<script lang="ts">
  // The user's own TikTok app and the login for uploading drafts (#127, ADR 0011).
  // The client secret is only sent to the backend, which keeps it in the credential store.
  import { onMount } from 'svelte';

  import { errorText, setupApi, type TikTokStatus } from '../api';
  import { t } from '../i18n/index.svelte';

  let status = $state<TikTokStatus | null>(null);
  let clientKey = $state('');
  let clientSecret = $state('');
  let editing = $state(false);
  let busy = $state(false);
  let error = $state('');
  let waiting = $state(false);

  async function run(action: () => Promise<void>) {
    error = '';
    busy = true;
    try {
      await action();
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
      waiting = false;
    }
  }

  async function load() {
    status = await setupApi.tiktokStatus();
    editing = !status.client_key;
    clientKey = status.client_key ?? '';
  }

  const save = () =>
    run(async () => {
      await setupApi.tiktokSetApp(clientKey.trim(), clientSecret.trim());
      clientSecret = '';
      await load();
    });

  const login = (stats: boolean) =>
    run(async () => {
      waiting = true;
      await setupApi.tiktokLogin(stats);
      await load();
    });

  const logout = () =>
    run(async () => {
      await setupApi.tiktokLogout();
      await load();
    });

  const remove = () =>
    run(async () => {
      await setupApi.tiktokRemoveApp();
      clientSecret = '';
      await load();
    });

  onMount(() => run(load));
</script>

<div class="mt-4 flex flex-col gap-3 text-sm">
  {#if status === null}
    <p class="text-fg-muted" role="status">{error || t('app.loading')}</p>
  {:else}
    {#if editing}
      <ol class="text-fg-muted list-decimal space-y-1 pl-5 text-xs">
        <li>{t('tiktok.guide.1')}</li>
        <li>{t('tiktok.guide.2')}</li>
        <li>{t('tiktok.guide.3')}</li>
        <li>{t('tiktok.guide.4')}</li>
        <li>{t('tiktok.guide.5')}</li>
      </ol>
      <label class="flex flex-col gap-1">
        <span class="text-fg">{t('tiktok.client_key')}</span>
        <input class="input w-full max-w-md" autocomplete="off" bind:value={clientKey} />
      </label>
      <label class="flex flex-col gap-1">
        <span class="text-fg">{t('tiktok.client_secret')}</span>
        <input
          class="input w-full max-w-md"
          type="password"
          autocomplete="off"
          aria-describedby="tiktok-secret-hint"
          bind:value={clientSecret}
        />
      </label>
      <p id="tiktok-secret-hint" class="text-fg-muted -mt-2 text-xs">
        {t('tiktok.client_secret.hint')}
      </p>
      <div class="flex gap-3">
        <button
          type="button"
          class="btn-primary"
          disabled={busy || !clientKey.trim() || !clientSecret.trim()}
          onclick={save}
        >
          {t('tiktok.save')}
        </button>
        {#if status.client_key}
          <button
            type="button"
            class="btn-secondary"
            disabled={busy}
            onclick={() => (editing = false)}
          >
            {t('tiktok.cancel')}
          </button>
        {/if}
      </div>
    {:else}
      <p class="text-fg">
        {t('tiktok.app', { key: status.client_key ?? '' })}
      </p>
      <p class="text-fg" role="status">
        {status.user
          ? t('tiktok.logged_in', { name: status.user.display_name || status.user.open_id })
          : t('tiktok.logged_out')}
      </p>
      {#if status.user}
        <p class="text-fg-muted text-xs">
          {status.stats ? t('tiktok.stats.on') : t('tiktok.stats.hint')}
        </p>
      {/if}
      {#if waiting}
        <p class="text-fg-muted text-xs" role="status">{t('tiktok.waiting')}</p>
      {/if}
      <div class="flex flex-wrap gap-3">
        {#if status.user}
          {#if !status.stats}
            <button type="button" class="btn-secondary" disabled={busy} onclick={() => login(true)}>
              {t('tiktok.stats.connect')}
            </button>
          {/if}
          <button type="button" class="btn-secondary" disabled={busy} onclick={logout}>
            {t('tiktok.logout')}
          </button>
        {:else}
          <button type="button" class="btn-primary" disabled={busy} onclick={() => login(false)}>
            {t('tiktok.login')}
          </button>
        {/if}
        <button
          type="button"
          class="btn-secondary"
          disabled={busy}
          onclick={() => (editing = true)}
        >
          {t('tiktok.change')}
        </button>
        <button type="button" class="btn-secondary" disabled={busy} onclick={remove}>
          {t('tiktok.remove')}
        </button>
      </div>
    {/if}
    {#if error}
      <p class="text-danger" role="alert">{error}</p>
    {/if}
  {/if}
</div>
