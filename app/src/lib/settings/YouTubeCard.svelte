<script lang="ts">
  // The user's own Google project and the login for uploading to YouTube (#561, ADR 0014).
  // The client secret is only sent to the backend, which keeps it in the credential store.
  import { onMount } from 'svelte';

  import { errorText, youtubeApi, type YouTubeStatus } from '../api';
  import { t } from '../i18n/index.svelte';
  import YouTubeLegal from '../components/YouTubeLegal.svelte';

  let status = $state<YouTubeStatus | null>(null);
  let clientId = $state('');
  let clientSecret = $state('');
  let editing = $state(false);
  let busy = $state(false);
  let error = $state('');
  let waiting = $state(false);

  async function run(action: () => Promise<unknown>) {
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
    status = await youtubeApi.status();
    editing = !status.client_id;
    clientId = status.client_id ?? '';
  }

  /** Run a command, then show what is stored now. */
  const act = (command: () => Promise<unknown>) =>
    run(async () => {
      await command();
      clientSecret = '';
      await load();
    });

  const login = () => {
    const done = act(youtubeApi.login);
    waiting = true;
    return done;
  };

  onMount(() => run(load));
</script>

<div class="mt-4 flex flex-col gap-3 text-sm">
  {#if status === null}
    <p class="text-fg-muted" role="status">{error || t('app.loading')}</p>
  {:else}
    {#if editing}
      <ol class="text-fg-muted list-decimal space-y-1 pl-5 text-xs">
        <li>{t('youtube.guide.1')}</li>
        <li>{t('youtube.guide.2')}</li>
        <li>{t('youtube.guide.3')}</li>
        <li>{t('youtube.guide.4')}</li>
        <li>{t('youtube.guide.5')}</li>
      </ol>
      <div>
        <button
          type="button"
          class="btn-secondary"
          onclick={() => run(() => youtubeApi.open({ page: 'console' }))}
        >
          {t('youtube.console')}
        </button>
      </div>
      <label class="flex flex-col gap-1">
        <span class="text-fg">{t('youtube.client_id')}</span>
        <input class="input w-full max-w-md" autocomplete="off" bind:value={clientId} />
      </label>
      <label class="flex flex-col gap-1">
        <span class="text-fg">{t('youtube.client_secret')}</span>
        <input
          class="input w-full max-w-md"
          type="password"
          autocomplete="off"
          aria-describedby="youtube-secret-hint"
          bind:value={clientSecret}
        />
      </label>
      <p id="youtube-secret-hint" class="text-fg-muted -mt-2 text-xs">
        {t('tiktok.client_secret.hint')}
      </p>
      <div class="flex gap-3">
        <button
          type="button"
          class="btn-primary"
          disabled={busy || !clientId.trim() || !clientSecret.trim()}
          onclick={() => act(() => youtubeApi.setApp(clientId.trim(), clientSecret.trim()))}
        >
          {t('youtube.save')}
        </button>
        {#if status.client_id}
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
      <p class="text-fg break-all">{t('youtube.app', { id: status.client_id ?? '' })}</p>
      <p class="text-fg" role="status">
        {status.channel
          ? t('youtube.logged_in', { name: status.channel.title || status.channel.id })
          : t('tiktok.logged_out')}
      </p>
      {#if waiting}
        <p class="text-fg-muted text-xs" role="status">{t('tiktok.waiting')}</p>
      {/if}
      <div class="flex flex-wrap gap-3">
        {#if status.channel}
          <button
            type="button"
            class="btn-secondary"
            disabled={busy}
            onclick={() => act(youtubeApi.logout)}
          >
            {t('tiktok.logout')}
          </button>
        {:else}
          <button type="button" class="btn-primary" disabled={busy} onclick={login}>
            {t('youtube.login')}
          </button>
        {/if}
        <button
          type="button"
          class="btn-secondary"
          disabled={busy}
          onclick={() => (editing = true)}
        >
          {t('youtube.change')}
        </button>
        <button
          type="button"
          class="btn-secondary"
          disabled={busy}
          onclick={() => act(youtubeApi.removeApp)}
        >
          {t('youtube.remove')}
        </button>
      </div>
    {/if}
    <YouTubeLegal />
    {#if error}
      <p class="text-danger" role="alert">{error}</p>
    {/if}
  {/if}
</div>
