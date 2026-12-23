<script lang="ts">
  // One clip over the gallery (#226): player, details, export and the editor. It fills the
  // window (#297) and stays modal, so leaving with edits that were not rendered asks first.
  import { convertFileSrc } from '@tauri-apps/api/core';
  import { X } from '@lucide/svelte';
  import { onMount } from 'svelte';

  import { clipsApi, errorText, type ClipItem, type Editor } from '../api';
  import { t } from '../i18n/index.svelte';
  import TikTokSend from './TikTokSend.svelte';
  import EditorWorkspace from './EditorWorkspace.svelte';

  let {
    clip,
    editors,
    onclose,
  }: {
    /** Replaced by the gallery when the clip was rendered again. */
    clip: ClipItem;
    /** Installed video editors (#129); the others get no button. */
    editors: Editor[];
    onclose: () => void;
  } = $props();

  let dialog: HTMLDialogElement;
  // svelte-ignore state_referenced_locally (the gallery keys this dialog by clip)
  let withMusic = $state(clip.music_exists);
  let error = $state('');
  let notice = $state('');
  let dirty = $state(false);
  /** Closing was asked for while there are edits. */
  let asking = $state(false);
  /** Where the user was when asked; "Keep editing" goes back there. */
  let before: HTMLElement | null = null;

  onMount(() => dialog.showModal());

  const playing = $derived(
    withMusic && clip.music_exists ? clip.music_file : clip.clean_exists ? clip.clean_file : null,
  );
  const seconds = $derived(Math.round(clip.end - clip.start));
  const clock = (s: number) =>
    `${Math.floor(s / 3600)}:${String(Math.floor((s % 3600) / 60)).padStart(2, '0')}:${String(Math.floor(s % 60)).padStart(2, '0')}`;

  function requestClose() {
    if (!dirty) {
      dialog.close();
    } else if (!asking) {
      before = document.activeElement as HTMLElement | null;
      asking = true;
    }
  }

  function keepEditing() {
    asking = false;
    before?.focus();
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key !== 'Escape') return;
    // Handled here: the browser would close the dialog on a second Esc without asking.
    event.preventDefault();
    if (asking) keepEditing();
    else requestClose();
  }

  async function attempt(action: () => Promise<unknown>, done = '') {
    error = '';
    notice = '';
    try {
      await action();
      notice = done;
    } catch (e) {
      error = errorText(e);
    }
  }

  const copyCaption = () =>
    attempt(() => navigator.clipboard.writeText(clip.caption), t('clips.copied'));
  const reveal = (path: string) => attempt(() => clipsApi.reveal(path));
  const openIn = (editor: Editor, dir: string) =>
    attempt(() => clipsApi.openIn(editor, dir, clip.vod_id), t(`clips.opened.${editor}`));
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="clip-title"
  class="bg-surface-2 text-fg m-0 h-dvh max-h-none w-dvw max-w-none overflow-hidden p-0"
  {onclose}
  oncancel={(e) => {
    e.preventDefault();
    requestClose();
  }}
  {onkeydown}
>
  <div class="flex h-full flex-col">
    <header class="border-line flex items-center gap-3 border-b px-5 py-3">
      <h2 id="clip-title" class="min-w-0 flex-1 truncate text-base font-medium" title={clip.title}>
        {clip.title}
      </h2>
      <button
        type="button"
        class="text-fg-muted hover:text-fg rounded p-1"
        aria-label={t('clips.edit.close')}
        onclick={requestClose}
      >
        <X size={20} aria-hidden="true" />
      </button>
    </header>

    {#if asking && dirty}
      <div
        role="alertdialog"
        aria-labelledby="clip-unsaved"
        class="border-line bg-surface flex flex-wrap items-center gap-3 border-b px-5 py-3"
      >
        <p id="clip-unsaved" class="text-warning min-w-0 flex-1 text-sm">
          {t('clips.edit.unsaved')}
        </p>
        <button
          type="button"
          class="btn-secondary"
          {@attach (button) => button.focus()}
          onclick={keepEditing}
        >
          {t('clips.edit.keep')}
        </button>
        <button type="button" class="btn-danger" onclick={() => dialog.close()}>
          {t('clips.edit.discard')}
        </button>
      </div>
    {/if}

    {#snippet details()}
      <div class="flex flex-wrap items-start gap-5">
        <div class="flex flex-col gap-3">
          {#if playing}
            {#key `${playing}@${clip.created_at}`}
              <!-- svelte-ignore a11y_media_has_caption (burned-in subtitles are part of the video) -->
              <video
                src={convertFileSrc(playing)}
                controls
                class="aspect-[9/16] h-[min(24rem,45vh)] rounded bg-black"
              ></video>
            {/key}
          {:else}
            <p class="text-danger w-64 text-sm">{t('clips.missing_detail')}</p>
          {/if}
          {#if clip.music_exists && clip.clean_exists}
            <div role="group" aria-label={t('clips.version')} class="flex gap-1 text-sm">
              <button
                type="button"
                class={withMusic ? 'btn-primary' : 'btn-secondary'}
                aria-pressed={withMusic}
                onclick={() => (withMusic = true)}
              >
                {t('clips.with_music')}
              </button>
              <button
                type="button"
                class={withMusic ? 'btn-secondary' : 'btn-primary'}
                aria-pressed={!withMusic}
                onclick={() => (withMusic = false)}
              >
                {t('clips.without_music')}
              </button>
            </div>
          {/if}
        </div>
        <div class="flex min-w-64 flex-1 flex-col gap-3">
          <dl class="text-sm">
            <dt class="text-fg-muted text-xs">{t('clips.hook')}</dt>
            <dd class="text-fg mb-2">{clip.hook || '—'}</dd>
            <dt class="text-fg-muted text-xs">{t('clips.caption')}</dt>
            <dd class="text-fg mb-2 whitespace-pre-wrap">{clip.caption || '—'}</dd>
            {#if clip.source !== 'vod'}
              <dt class="text-fg-muted text-xs">{t('clips.length')}</dt>
              <dd class="text-fg tabular-nums">{seconds} s</dd>
            {:else}
              <dt class="text-fg-muted text-xs">{t('clips.in_vod')}</dt>
              <dd class="text-fg tabular-nums">{clock(clip.start)} – {clock(clip.end)}</dd>
            {/if}
          </dl>
          <div class="flex flex-wrap gap-2">
            <button type="button" class="btn-secondary" onclick={copyCaption}>
              {t('clips.copy_caption')}
            </button>
            <TikTokSend file={playing} caption={clip.caption} />
            {#if playing}
              <button type="button" class="btn-secondary" onclick={() => reveal(playing)}>
                {t('clips.reveal')}
              </button>
            {/if}
            {#if clip.resolve_dir}
              {const dir = $derived(clip.resolve_dir)}
              <button type="button" class="btn-secondary" onclick={() => reveal(dir)}>
                {t('clips.resolve')}
              </button>
              {#each editors as editor (editor)}
                {#if editor !== 'premiere' || clip.premiere}
                  <button type="button" class="btn-secondary" onclick={() => openIn(editor, dir)}>
                    {t(`clips.open.${editor}`)}
                  </button>
                {/if}
              {/each}
            {/if}
          </div>
          {#if error}
            <p role="alert" class="text-danger text-sm break-words">{error}</p>
          {/if}
          {#if notice}
            <p role="status" class="text-fg-muted text-xs">{notice}</p>
          {/if}
        </div>
      </div>
    {/snippet}

    <div class="min-h-0 flex-1">
      {#if clip.source === 'vod' || clip.source === 'twitch_clip'}
        {#key clip.created_at}
          <EditorWorkspace {clip} bind:dirty {details} />
        {/key}
      {:else}
        <div class="mx-auto h-full max-w-5xl overflow-y-auto p-5">
          {@render details()}
        </div>
      {/if}
    </div>
  </div>
</dialog>
