<script lang="ts">
  // Send the clip on screen to the user's TikTok inbox as a draft (#127). The caption goes to
  // the clipboard, since a draft carries none; the post is finished in the TikTok app. A file
  // that was sent before says so, and sending it again needs a second click: TikTok counts
  // unposted drafts (at most 5 in 24 hours).
  import { Check } from '@lucide/svelte';
  import { onMount, untrack } from 'svelte';

  import { errorText, onTikTokUpload, setupApi, tiktokApi, type TikTokDraft } from '../api';
  import { i18n, t } from '../i18n/index.svelte';
  import { pop } from '../motion';

  let { file, caption }: { file: string | null; caption: string } = $props();

  /** Wait between status questions; TikTok allows 30 a minute. */
  const POLL_MS = 3000;
  /** After this many questions the draft is left to TikTok and not sent again. */
  const POLLS = 100;

  let ready = $state<boolean | null>(null);
  let phase = $state<'idle' | 'uploading' | 'processing' | 'failed'>('idle');
  let percent = $state(0);
  let error = $state('');
  /** The latest draft of the file on screen, if it was sent before. */
  let draft = $state<TikTokDraft | null>(null);
  let confirming = $state(false);
  /** The draft arrived while this was on screen. */
  let arrived = $state(false);

  onMount(() => {
    setupApi
      .tiktokStatus()
      .then((s) => (ready = s.user !== null))
      .catch(() => (ready = false));
  });

  // The version on screen changed (with or without music): show what is known of that file.
  $effect(() => {
    const path = file;
    untrack(() => {
      draft = null;
      arrived = false;
      confirming = false;
      if (phase === 'failed') phase = 'idle';
    });
    if (path) void load(path);
  });

  async function load(path: string) {
    try {
      let known = await tiktokApi.draft(path);
      if (known?.state === 'processing') {
        // Ask TikTok once whether the draft has arrived since; the backend stores the answer.
        await tiktokApi.draftStatus(known.publish_id).catch(() => {});
        known = await tiktokApi.draft(path);
      }
      if (file === path) draft = known;
    } catch {
      // Without the record the button still works; the second click is just not asked for.
    }
  }

  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

  async function send() {
    if (!file) return;
    const path = file;
    error = '';
    arrived = false;
    percent = 0;
    confirming = false;
    phase = 'uploading';
    let unlisten: (() => void) | undefined;
    try {
      unlisten = await onTikTokUpload((p) => {
        if (p.path === path) percent = Math.floor((p.sent / p.total) * 100);
      });
      await navigator.clipboard.writeText(caption).catch(() => {});
      const id = await tiktokApi.uploadDraft(path);
      // The other version may be on screen by now; only the sent file's record is shown.
      let sent: TikTokDraft = {
        file: path,
        publish_id: id,
        state: 'processing',
        sent_at: Date.now(),
      };
      const show = (next: TikTokDraft) => {
        sent = next;
        if (file === path) draft = next;
      };
      show(sent);
      phase = 'processing';
      for (let i = 0; i < POLLS; i++) {
        const status = await tiktokApi.draftStatus(id);
        if (status.state === 'failed') {
          error = t('tiktok.send.failed', { reason: status.reason });
          show({ ...sent, state: 'failed' });
          phase = 'failed';
          return;
        }
        if (status.state !== 'processing') {
          show({ ...sent, state: status.state });
          arrived = file === path;
          break;
        }
        await sleep(POLL_MS);
      }
      phase = 'idle';
    } catch (e) {
      error = errorText(e);
      phase = 'failed';
    } finally {
      unlisten?.();
    }
  }

  const busy = $derived(phase === 'uploading' || phase === 'processing');
  const when = (ms: number) =>
    new Date(ms).toLocaleString(i18n.locale, { dateStyle: 'medium', timeStyle: 'short' });
</script>

{#if ready}
  {#if draft && !busy}
    <button
      type="button"
      class="btn-secondary"
      disabled={!file || confirming}
      onclick={() => (confirming = true)}
    >
      {t('tiktok.send.again')}
    </button>
  {:else}
    <button type="button" class="btn-secondary" disabled={!file || busy} onclick={send}>
      {t('tiktok.send')}
    </button>
  {/if}
{/if}
{#if busy}
  <p role="status" class="text-fg-muted basis-full text-xs">
    {phase === 'uploading'
      ? t('tiktok.send.uploading', { pct: percent })
      : t('tiktok.send.processing')}
  </p>
{:else if draft}
  <p role="status" class="text-fg-muted flex basis-full items-center gap-1.5 text-xs">
    {#if arrived}
      <span in:pop|global class="text-success"><Check size={14} aria-hidden="true" /></span>
    {/if}
    {t(`tiktok.sent.${draft.state}`, { when: when(draft.sent_at) })}
  </p>
{/if}
{#if confirming}
  <div class="border-warning basis-full rounded border px-3 py-2 text-xs">
    <p class="text-fg">{t('tiktok.send.confirm')}</p>
    <div class="mt-2 flex gap-2">
      <button type="button" class="btn-primary" onclick={send}>
        {t('tiktok.send.confirm_yes')}
      </button>
      <button type="button" class="btn-secondary" onclick={() => (confirming = false)}>
        {t('tiktok.cancel')}
      </button>
    </div>
  </div>
{/if}
{#if phase === 'failed'}
  <p role="alert" class="text-danger basis-full text-xs">{error}</p>
{/if}
