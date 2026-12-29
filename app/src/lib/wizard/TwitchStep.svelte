<script lang="ts">
  import { onMount, tick } from 'svelte';

  import { errorText, saveErrorText, setupApi, type TwitchPrompt, type TwitchUser } from '../api';
  import { t } from '../i18n/index.svelte';
  import { toast } from '../toast.svelte';
  import Loading from '../components/Loading.svelte';
  import { shakeInvalid } from '../motion';
  import Check from './Check.svelte';

  let { ready = $bindable(false), busy = $bindable(false) }: { ready?: boolean; busy?: boolean } =
    $props();

  let user = $state<TwitchUser | null>(null);
  let prompt = $state<TwitchPrompt | null>(null);
  let channel = $state('');
  let savedChannel = $state('');
  let error = $state('');
  /** `error` is about the typed channel name. */
  let refused = $state(false);
  /** The saved channel and the login are known (also after a failed load). */
  let loaded = $state(false);

  /** Store the channel in the settings (the login name after a Twitch login). */
  async function saveChannel(name: string) {
    const settings = await setupApi.settingsLoad();
    settings.config.pipeline.channel = name;
    await setupApi.settingsSave(settings.config);
    savedChannel = name;
    channel = name;
  }

  async function refresh() {
    error = '';
    try {
      const settings = await setupApi.settingsLoad();
      savedChannel = settings.config.pipeline.channel;
      channel = savedChannel;
      user = await setupApi.twitchStatus();
    } catch (e) {
      error = errorText(e);
    }
    loaded = true;
  }

  async function connect() {
    error = '';
    refused = false;
    busy = true;
    try {
      prompt = await setupApi.twitchLoginStart();
      await setupApi.twitchOpenActivation(prompt.verification_uri).catch(() => undefined);
      user = await setupApi.twitchLoginWait();
      if (!savedChannel) await saveChannel(user.login);
    } catch (e) {
      error = saveErrorText(e);
    } finally {
      prompt = null;
      busy = false;
    }
  }

  async function copyCode() {
    try {
      await navigator.clipboard.writeText(prompt?.user_code ?? '');
      toast(t('wizard.twitch.copied'));
    } catch {
      // The code is on screen and can be typed
    }
  }

  async function submitChannel(event: SubmitEvent) {
    event.preventDefault();
    const form = event.currentTarget as HTMLFormElement;
    error = '';
    refused = false;
    try {
      await saveChannel(channel.trim().toLowerCase());
    } catch (e) {
      error = saveErrorText(e);
      refused = true;
      await tick();
      shakeInvalid(form);
    }
  }

  $effect(() => {
    ready = user != null || savedChannel !== '';
  });

  onMount(refresh);
</script>

<p class="text-fg-muted mb-4 text-sm">{t('wizard.twitch.intro')}</p>
{#if !loaded}
  <Loading label={t('wizard.checking')} />
{:else if user}
  <ul class="mb-4 flex flex-col gap-2">
    <Check
      ok={true}
      label={t('wizard.twitch.connected', { login: user.login })}
      detail={savedChannel ? t('wizard.twitch.channel', { channel: savedChannel }) : ''}
    />
  </ul>
{:else if prompt}
  <div class="bg-surface-2 mb-4 flex flex-col gap-2 rounded-lg px-4 py-4" aria-live="polite">
    <p class="text-fg text-sm">{t('wizard.twitch.enter_code', { url: prompt.verification_uri })}</p>
    <p class="text-fg font-mono text-2xl tracking-widest">{prompt.user_code}</p>
    <div class="flex gap-2">
      <button
        type="button"
        class="btn-secondary"
        onclick={() =>
          prompt && setupApi.twitchOpenActivation(prompt.verification_uri).catch(() => undefined)}
      >
        {t('wizard.twitch.open')}
      </button>
      <button type="button" class="btn-secondary" onclick={copyCode}>
        {t('wizard.twitch.copy')}
      </button>
    </div>
    <p class="text-fg-muted text-xs">{t('wizard.twitch.waiting')}</p>
  </div>
{:else}
  <button type="button" class="btn-primary mb-6" onclick={connect}>
    {t('wizard.twitch.connect')}
  </button>
  <form class="flex flex-col gap-2" onsubmit={submitChannel}>
    <label for="channel" class="text-fg text-sm">{t('wizard.twitch.manual')}</label>
    <div class="flex gap-2">
      <input
        id="channel"
        bind:value={channel}
        autocomplete="off"
        spellcheck="false"
        class="input flex-1"
        aria-invalid={refused || undefined}
        aria-describedby={refused ? 'channel-err' : undefined}
        oninput={() => (refused = false)}
      />
      <button type="submit" class="btn-secondary" disabled={!channel.trim()}>
        {t('wizard.save')}
      </button>
    </div>
    {#if savedChannel}
      <p class="text-success text-xs">{t('wizard.twitch.channel', { channel: savedChannel })}</p>
    {/if}
  </form>
{/if}
{#if error}
  <p id="channel-err" role="alert" class="text-danger mt-3 text-sm break-words">{error}</p>
{/if}
