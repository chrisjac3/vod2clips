<script lang="ts">
  // Send the clip on screen to the user's TikTok inbox as a draft (#127). The caption goes to
  // the clipboard, since a draft carries none; the post is finished in the TikTok app.
  import { onMount } from 'svelte';

  import { errorText, onTikTokUpload, setupApi, tiktokApi } from '../api';
  import { t } from '../i18n/index.svelte';

  let { file, caption }: { file: string | null; caption: string } = $props();

  /** Wait between status questions; TikTok allows 30 a minute. */
  const POLL_MS = 3000;
  /** After this many questions the draft is left to TikTok and not sent again. */
  const POLLS = 100;

  let ready = $state<boolean | null>(null);
  let phase = $state<'idle' | 'uploading' | 'processing' | 'done' | 'pending' | 'failed'>('idle');
  let percent = $state(0);
  let error = $state('');

  onMount(() => {
    setupApi
      .tiktokStatus()
      .then((s) => (ready = s.user !== null))
      .catch(() => (ready = false));
  });

  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

  async function send() {
    if (!file) return;
    const path = file;
    error = '';
    percent = 0;
    phase = 'uploading';
    let unlisten: (() => void) | undefined;
    try {
      unlisten = await onTikTokUpload((p) => {
        if (p.path === path) percent = Math.floor((p.sent / p.total) * 100);
      });
      await navigator.clipboard.writeText(caption).catch(() => {});
      const id = await tiktokApi.uploadDraft(path);
      phase = 'processing';
      for (let i = 0; i < POLLS; i++) {
        const status = await tiktokApi.draftStatus(id);
        if (status.state === 'failed') {
          error = t('tiktok.send.failed', { reason: status.reason });
          phase = 'failed';
          return;
        }
        if (status.state !== 'processing') {
          phase = 'done';
          return;
        }
        await sleep(POLL_MS);
      }
      phase = 'pending';
    } catch (e) {
      error = errorText(e);
      phase = 'failed';
    } finally {
      unlisten?.();
    }
  }

  const busy = $derived(phase === 'uploading' || phase === 'processing');
</script>

{#if ready}
  <button
    type="button"
    class="btn-secondary"
    disabled={!file || busy || phase === 'done' || phase === 'pending'}
    onclick={send}
  >
    {phase === 'done' || phase === 'pending' ? t('tiktok.send.sent') : t('tiktok.send')}
  </button>
{/if}
{#if phase !== 'idle'}
  <p
    role={phase === 'failed' ? 'alert' : 'status'}
    class="basis-full text-xs {phase === 'failed' ? 'text-danger' : 'text-fg-muted'}"
  >
    {#if phase === 'uploading'}
      {t('tiktok.send.uploading', { pct: percent })}
    {:else if phase === 'processing'}
      {t('tiktok.send.processing')}
    {:else if phase === 'done'}
      {t('tiktok.send.done')}
    {:else if phase === 'pending'}
      {t('tiktok.send.pending')}
    {:else}
      {error}
    {/if}
  </p>
{/if}
