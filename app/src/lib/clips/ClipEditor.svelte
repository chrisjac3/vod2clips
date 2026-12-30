<script lang="ts">
  // One clip over the gallery (#226): preview, details, export and the editor. It fills the
  // window (#297) and stays modal, so leaving with edits that were not rendered asks first.
  import { convertFileSrc } from '@tauri-apps/api/core';
  import { Sparkles, X } from '@lucide/svelte';
  import { onMount, untrack } from 'svelte';

  import { clipsApi, errorText, vodsApi, type ClipItem, type Editor } from '../api';
  import { t } from '../i18n/index.svelte';
  import Toasts from '../components/Toasts.svelte';
  import { toast } from '../toast.svelte';
  import { failureText } from '../vods/failure';
  import { queue } from '../vods/queue.svelte';
  import AiEditPanel from './AiEditPanel.svelte';
  import TikTokSend from './TikTokSend.svelte';
  import YouTubeSend from './YouTubeSend.svelte';
  import EditorWorkspace from './EditorWorkspace.svelte';

  let {
    clip,
    editors,
    onclose,
    oncaption,
  }: {
    /** Replaced by the gallery when the clip was rendered again. */
    clip: ClipItem;
    /** Installed video editors (#129); the others get no button. */
    editors: Editor[];
    onclose: () => void;
    /** The caption was changed and saved (#478). */
    oncaption: (caption: string) => void;
  } = $props();

  type Version = 'music' | 'clean' | 'ai';

  let dialog: HTMLDialogElement;
  // svelte-ignore state_referenced_locally (the gallery keys this dialog by clip)
  let chosen = $state<Version>(clip.music_exists ? 'music' : 'clean');
  let error = $state('');
  let dirty = $state(false);
  /** The same for changes to the AI's edit (#474). */
  let aiDirty = $state(false);
  /** Closing was asked for while there are edits. */
  let asking = $state(false);
  /** Where the user was when asked; "Keep editing" goes back there. */
  let before: HTMLElement | null = null;

  onMount(() => {
    dialog.showModal();
    // The VOD keeps its status after an AI edit, so a failure shows up here
    return queue.onChanges((changes) => {
      const failed = changes.find((c) => c.ai_cut && c.vod_id === clip.vod_id && c.error);
      if (!failed) return;
      error = t('clips.ai.failed', { error: failureText(failed.error ?? '') });
    });
  });

  const files = $derived<Record<Version, string | null>>({
    music: clip.music_exists ? clip.music_file : null,
    clean: clip.clean_exists ? clip.clean_file : null,
    ai: clip.ai_file,
  });
  const versions = $derived((['music', 'clean', 'ai'] as const).filter((v) => files[v]));
  /** The version to send and to show in the folder: the chosen one, else the first there is. */
  const version = $derived(files[chosen] ? chosen : versions[0]);
  const file = $derived(version ? files[version] : null);
  /** Has a live preview, the only one shown (#553); own videos only have their finished files. */
  const editable = $derived(clip.source === 'vod' || clip.source === 'twitch_clip');
  const normal = (): Version => (clip.music_exists ? 'music' : 'clean');
  const VERSION_TEXT = {
    music: 'clips.with_music',
    clean: 'clips.without_music',
    ai: 'clips.ai.version',
  } as const;
  const seconds = $derived(Math.round(clip.end - clip.start));
  const clock = (s: number) =>
    `${Math.floor(s / 3600)}:${String(Math.floor((s % 3600) / 60)).padStart(2, '0')}:${String(Math.floor(s % 60)).padStart(2, '0')}`;

  async function requestClose() {
    // Esc leaves the field without its `change` event
    saving = saveCaption();
    if ((await saving) && !dirty && !aiDirty) {
      dialog.close();
    } else if (!warned) {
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
    if (warned) keepEditing();
    else void requestClose();
  }

  async function attempt(action: () => Promise<unknown>, done = '') {
    error = '';
    try {
      await action();
      if (done) toast(done);
    } catch (e) {
      error = errorText(e);
    }
  }

  let asked = $state(false);
  /** A job of this clip's VOD runs, or the clip waits for its AI edit: a second click costs again. */
  const aiWaiting = $derived(
    queue.runningId === clip.vod_id ||
      queue.jobs.pending.some(
        (j) =>
          j.ai_cut && j.vod_id === clip.vod_id && (!j.clips.length || j.clips.includes(clip.index)),
      ),
  );
  /** The AI works on this clip now, not only soon. */
  const aiRunning = $derived(
    queue.jobs.state.state === 'running' &&
      queue.jobs.running?.vod_id === clip.vod_id &&
      !!queue.jobs.running.ai_cut,
  );
  const aiCut = () =>
    attempt(async () => {
      asked = true;
      try {
        queue.jobs = await vodsApi.aiCut(clip.vod_id, [clip.index]);
      } finally {
        asked = false;
      }
    }, t('clips.ai.queued'));

  // A caption is no part of the video: it is saved on its own, without rendering (#478)
  let caption = $state(untrack(() => clip.caption));
  /** The last save, for whoever must not overtake it. */
  let saving: Promise<boolean> = Promise.resolve(true);
  /** What was saved last. */
  let savedCaption = untrack(() => clip.caption);
  /** Why the text in the field could not be saved; empty when it is saved. */
  let captionError = $state('');
  /** The question about the edits is on screen. */
  const warned = $derived(asking && (dirty || aiDirty || captionError !== ''));
  $effect(() => {
    // Rendered again meanwhile, e.g. an AI edit with a caption of its own
    if (clip.caption !== savedCaption) caption = savedCaption = clip.caption;
  });
  async function saveCaption(): Promise<boolean> {
    const text = caption.trim();
    if (text === savedCaption) {
      captionError = '';
      return true;
    }
    let saved = false;
    await attempt(async () => {
      await clipsApi.setCaption(clip.vod_id, clip.index, text);
      saved = true;
      savedCaption = text;
      oncaption(text);
    }, t('clips.caption_saved'));
    captionError = saved ? '' : error;
    return saved;
  }

  const copyCaption = () =>
    attempt(() => navigator.clipboard.writeText(caption), t('clips.copied'));
  const reveal = (path: string) => attempt(() => clipsApi.reveal(path));
  const openIn = (editor: Editor, dir: string) =>
    attempt(() => clipsApi.openIn(editor, dir, clip.vod_id), t(`clips.opened.${editor}`));
</script>

<dialog
  bind:this={dialog}
  aria-labelledby="clip-title"
  class="fade-in bg-canvas text-fg m-0 h-dvh max-h-none w-dvw max-w-none overflow-hidden p-0"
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
        class="press text-fg-muted hover:text-fg rounded p-1"
        aria-label={t('clips.edit.close')}
        onclick={requestClose}
      >
        <X size={20} aria-hidden="true" />
      </button>
    </header>

    {#if warned}
      <div
        role="alertdialog"
        aria-labelledby="clip-unsaved"
        class="popup flex flex-wrap items-center gap-3 border-b px-5 py-3"
      >
        <p id="clip-unsaved" class="text-warning min-w-0 flex-1 text-sm">
          {#if captionError}
            {t('clips.edit.caption_unsaved', { error: captionError })}
          {/if}
          {#if dirty || aiDirty}
            {t('clips.edit.unsaved')}
          {:else}
            {t('clips.edit.close_anyway')}
          {/if}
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

    {#snippet finished(path: string, size: string)}
      {#key `${path}@${clip.created_at}`}
        <!-- svelte-ignore a11y_media_has_caption (burned-in subtitles are part of the video) -->
        <video
          src={convertFileSrc(path)}
          controls
          aria-label={t('clips.finished')}
          class="aspect-[9/16] rounded bg-black {size}"
        ></video>
      {/key}
    {/snippet}

    <!-- The live preview cannot show the AI's edit: its video takes the monitor's place -->
    {#snippet aiEdit()}
      {#if clip.ai_file}
        <div class="flex h-full flex-col gap-2">
          {@render finished(clip.ai_file, 'min-h-0 flex-1')}
          <p class="text-fg-muted text-xs">{t('clips.ai.watching')}</p>
          <button
            type="button"
            class="btn-secondary self-start text-xs"
            onclick={() => (chosen = normal())}
          >
            {t('clips.ai.to_preview')}
          </button>
        </div>
      {/if}
    {/snippet}

    {#snippet details()}
      <div class="flex flex-wrap items-start gap-5">
        {#if !editable && file}
          {@render finished(file, 'h-[min(24rem,45vh)]')}
        {/if}
        <div class="flex min-w-64 flex-1 flex-col gap-3">
          <dl class="text-sm">
            <dt class="text-fg-muted text-xs">{t('clips.hook')}</dt>
            <dd class="text-fg mb-2">{clip.hook || '—'}</dd>
            <dt id="clip-caption" class="text-fg-muted text-xs">{t('clips.caption')}</dt>
            <dd class="mb-2">
              <textarea
                class="input mt-1 w-full"
                rows="3"
                maxlength="2200"
                aria-labelledby="clip-caption"
                bind:value={caption}
                onchange={() => (saving = saveCaption())}></textarea>
            </dd>
            {#if clip.source !== 'vod'}
              <dt class="text-fg-muted text-xs">{t('clips.length')}</dt>
              <dd class="text-fg tabular-nums">{seconds} s</dd>
            {:else}
              <dt class="text-fg-muted text-xs">{t('clips.in_vod')}</dt>
              <dd class="text-fg tabular-nums">{clock(clip.start)} – {clock(clip.end)}</dd>
            {/if}
          </dl>
          {#if !file}
            <p class="text-danger text-sm">{t('clips.missing_detail')}</p>
          {:else if versions.length > 1 || files.ai}
            <div role="group" aria-labelledby="clip-version" class="flex flex-col gap-1">
              <p id="clip-version" class="text-fg-muted text-xs">{t('clips.version')}</p>
              <div class="flex flex-wrap gap-1 text-sm">
                {#each versions as v (v)}
                  <button
                    type="button"
                    class={version === v ? 'btn-primary' : 'btn-secondary'}
                    aria-pressed={version === v}
                    onclick={() => (chosen = v)}
                  >
                    {t(VERSION_TEXT[v])}
                  </button>
                {/each}
              </div>
            </div>
          {/if}
          <div class="flex flex-wrap gap-2">
            <button type="button" class="btn-secondary" onclick={copyCaption}>
              {t('clips.copy_caption')}
            </button>
            <TikTokSend {file} {caption} />
            <YouTubeSend {file} title={clip.title} {caption} />
            {#if file}
              <button type="button" class="btn-secondary" onclick={() => reveal(file)}>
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
          {#if clip.source !== 'own_video' && (clip.clean_exists || clip.music_exists)}
            <div class="flex flex-col items-start gap-1">
              <button
                type="button"
                class="btn-secondary inline-flex items-center gap-1.5"
                aria-describedby="clip-ai-hint"
                disabled={dirty || asked || aiWaiting}
                onclick={aiCut}
              >
                <Sparkles size={16} aria-hidden="true" />
                {t(clip.ai_file ? 'clips.ai.again' : 'clips.ai.button')}
              </button>
              <p id="clip-ai-hint" class="text-fg-muted text-xs">
                <span class={{ shimmer: !dirty && aiRunning }}>
                  {t(dirty ? 'clips.ai.dirty' : aiWaiting ? 'clips.ai.waiting' : 'clips.ai.hint')}
                </span>
              </p>
            </div>
          {/if}
          {#if clip.ai_plan}
            <AiEditPanel {clip} disabled={dirty || asked || aiWaiting} bind:dirty={aiDirty} />
          {/if}
          {#if error}
            <p role="alert" class="text-danger text-sm break-words">{error}</p>
          {/if}
        </div>
      </div>
    {/snippet}

    <div class="min-h-0 flex-1">
      {#if editable}
        {#key clip.created_at}
          <EditorWorkspace
            {clip}
            bind:dirty
            {details}
            finished={chosen === 'ai' && clip.ai_file ? aiEdit : undefined}
            captionSaved={() => saving}
          />
        {/key}
      {:else}
        <div class="mx-auto h-full max-w-5xl overflow-y-auto p-5">
          {@render details()}
        </div>
      {/if}
    </div>
  </div>
  <Toasts />
</dialog>
