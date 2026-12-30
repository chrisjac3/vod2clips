<script lang="ts">
  // Upload the clip on screen to the user's YouTube channel (#561). Unlike a TikTok draft the
  // video is on YouTube at once, so title, description and visibility are asked for first, and
  // the visibility starts as private.
  import { onMount, untrack } from 'svelte';

  import {
    errorText,
    onYouTubeUpload,
    youtubeApi,
    type YouTubePrivacy,
    type YouTubeUpload,
  } from '../api';
  import YouTubeLegal from '../components/YouTubeLegal.svelte';
  import { i18n, t } from '../i18n/index.svelte';

  let { file, title, caption }: { file: string | null; title: string; caption: string } = $props();

  /** YouTube's limits: characters of a title, bytes of a description. */
  const TITLE_MAX = 100;
  const DESCRIPTION_MAX = 5000;
  const PRIVACIES: YouTubePrivacy[] = ['private', 'unlisted', 'public'];
  const uid = $props.id();

  let channel = $state<string | null>(null);
  let open = $state(false);
  let busy = $state(false);
  let percent = $state(0);
  let error = $state('');
  /** The latest upload of the file on screen. */
  let uploaded = $state<YouTubeUpload | null>(null);

  let videoTitle = $state('');
  let description = $state('');
  let privacy = $state<YouTubePrivacy>('private');
  let madeForKids = $state(false);

  const problem = $derived(
    !videoTitle.trim()
      ? t('youtube.send.no_title')
      : /[<>]/.test(videoTitle + description)
        ? t('youtube.send.brackets')
        : new TextEncoder().encode(description).length > DESCRIPTION_MAX
          ? t('youtube.send.too_long')
          : '',
  );

  onMount(() => {
    youtubeApi
      .status()
      .then((s) => (channel = s.channel && (s.channel.title || s.channel.id)))
      .catch(() => {});
  });

  // The version on screen changed (with or without music): show what is known of that file.
  $effect(() => {
    const path = file;
    untrack(() => {
      uploaded = null;
      error = '';
    });
    if (!path) return;
    youtubeApi
      .uploaded(path)
      .then((known) => {
        if (file === path) uploaded = known;
      })
      .catch(() => {}); // without the record the upload still works
  });

  function show() {
    videoTitle = title.slice(0, TITLE_MAX);
    description = caption;
    error = '';
    open = true;
  }

  async function send() {
    if (!file || problem) return;
    const path = file;
    error = '';
    percent = 0;
    busy = true;
    let unlisten: (() => void) | undefined;
    try {
      unlisten = await onYouTubeUpload((p) => {
        if (p.path === path) percent = Math.floor((p.sent / p.total) * 100);
      });
      const done = await youtubeApi.upload(path, {
        title: videoTitle,
        description,
        privacy,
        made_for_kids: madeForKids,
      });
      open = false;
      // The other version may be on screen by now; only the sent file's record is shown.
      if (file === path) uploaded = done;
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
      unlisten?.();
    }
  }

  const when = (ms: number) =>
    new Date(ms).toLocaleString(i18n.locale, { dateStyle: 'medium', timeStyle: 'short' });
</script>

{#if channel}
  <button
    type="button"
    class="btn-secondary"
    aria-expanded={open}
    disabled={!file || busy}
    onclick={() => (open ? (open = false) : show())}
  >
    {t(uploaded ? 'youtube.send.again' : 'youtube.send')}
  </button>
  {#if uploaded}
    {const video = $derived(uploaded)}
    <p role="status" class="text-fg-muted basis-full text-xs">
      {t('youtube.sent', {
        when: when(video.sent_at),
        privacy: t(`youtube.privacy.${video.privacy}`),
      })}
      <button
        type="button"
        class="hover:text-fg underline underline-offset-2"
        onclick={() => youtubeApi.open({ page: 'video', id: video.video_id })}
      >
        {t('youtube.sent.open')}
      </button>
    </p>
  {/if}
  {#if open}
    <form
      class="border-line flex basis-full flex-col gap-3 rounded border p-3 text-sm"
      aria-label={t('youtube.send')}
      onsubmit={(e) => {
        e.preventDefault();
        void send();
      }}
    >
      <p class="text-fg-muted text-xs">{t('youtube.send.channel', { name: channel })}</p>
      {#if uploaded}
        <p class="text-warning text-xs">{t('youtube.send.twice')}</p>
      {/if}
      <label class="flex flex-col gap-1">
        <span class="text-fg">{t('youtube.send.title')}</span>
        <input class="input" maxlength={TITLE_MAX} disabled={busy} bind:value={videoTitle} />
      </label>
      <label class="flex flex-col gap-1">
        <span class="text-fg">{t('youtube.send.description')}</span>
        <textarea class="input" rows="4" disabled={busy} bind:value={description}></textarea>
      </label>
      <label class="flex flex-col gap-1">
        <span class="text-fg">{t('youtube.send.privacy')}</span>
        <select class="input" disabled={busy} bind:value={privacy}>
          {#each PRIVACIES as p (p)}
            <option value={p}>{t(`youtube.privacy.${p}`)}</option>
          {/each}
        </select>
      </label>
      <label class="flex items-center gap-2">
        <input type="checkbox" disabled={busy} bind:checked={madeForKids} />
        <span class="text-fg">{t('youtube.send.kids')}</span>
      </label>
      <p class="text-fg-muted text-xs">{t('youtube.send.short')}</p>
      <YouTubeLegal />
      {#if problem}
        <p id="{uid}-problem" class="text-danger text-xs">{problem}</p>
      {/if}
      <div class="flex gap-2">
        <button
          type="submit"
          class="btn-primary"
          disabled={busy || !file || !!problem}
          aria-describedby={problem ? `${uid}-problem` : undefined}
        >
          {t('youtube.send.go')}
        </button>
        {#if !busy}
          <button type="button" class="btn-secondary" onclick={() => (open = false)}>
            {t('tiktok.cancel')}
          </button>
        {/if}
      </div>
    </form>
  {/if}
  {#if busy}
    <p role="status" class="text-fg-muted basis-full text-xs">
      {t('youtube.send.uploading', { pct: percent })}
    </p>
  {/if}
  {#if error}
    <p role="alert" class="text-danger basis-full text-xs">{error}</p>
  {/if}
{/if}
