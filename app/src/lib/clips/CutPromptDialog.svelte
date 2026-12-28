<script lang="ts">
  // Asks what the AI should make of the user's own videos before it cuts them (#513): one prompt
  // for all of them and, with several videos, one more for each that needs it. All are optional.
  import { X } from '@lucide/svelte';
  import { onMount } from 'svelte';

  import { errorText, type OwnVideo } from '../api';
  import { t } from '../i18n/index.svelte';

  let {
    files,
    onstart,
    onclose,
  }: {
    files: string[];
    onstart: (videos: OwnVideo[], prompt: string) => Promise<void>;
    onclose: () => void;
  } = $props();

  /** The core cuts longer prompts (`MAX_WISH`). */
  const MAX = 1000;

  let dialog = $state<HTMLDialogElement>();
  let prompt = $state('');
  /** The prompts of single videos by path; a video without one has no field open. */
  let own = $state<Record<string, string>>({});
  let error = $state('');
  let sending = $state(false);

  let field = $state<HTMLTextAreaElement>();
  onMount(() => {
    dialog?.showModal();
    field?.focus(); // not the close button
  });

  const name = (file: string) => file.split(/[\\/]/).pop() || file;

  async function start() {
    error = '';
    sending = true;
    try {
      await onstart(
        files.map((file) => ({ file, prompt: own[file] ?? '' })),
        prompt,
      );
      dialog?.close();
    } catch (e) {
      error = errorText(e);
    } finally {
      sending = false;
    }
  }
</script>

{#snippet count(text: string)}
  <span class="text-fg-muted self-end text-xs tabular-nums">
    {t('clips.prompt.count', { n: text.length, max: MAX })}
  </span>
{/snippet}

<dialog
  bind:this={dialog}
  {onclose}
  aria-labelledby="cut-prompt-title"
  class="popup rounded-card m-auto max-h-[85vh] w-[min(36rem,92vw)] overflow-hidden border p-0 backdrop:bg-black/60"
>
  <form
    class="flex max-h-[85vh] flex-col"
    onsubmit={(e) => {
      e.preventDefault();
      void start();
    }}
  >
    <header class="border-line flex items-center gap-3 border-b px-5 py-3">
      <h2 id="cut-prompt-title" class="min-w-0 flex-1 truncate text-base font-medium">
        {files.length === 1
          ? t('clips.prompt.title', { name: name(files[0] ?? '') })
          : t('clips.prompt.title_n', { n: files.length })}
      </h2>
      <button
        type="button"
        class="text-fg-muted hover:text-fg rounded p-1"
        aria-label={t('clips.prompt.cancel')}
        onclick={() => dialog?.close()}
      >
        <X size={20} aria-hidden="true" />
      </button>
    </header>
    <div class="flex flex-col gap-4 overflow-y-auto px-5 py-4 text-sm">
      <div class="flex flex-col gap-1">
        <label for="cut-prompt" class="font-medium">
          {t(files.length === 1 ? 'clips.prompt.label' : 'clips.prompt.label_all')}
        </label>
        <textarea
          id="cut-prompt"
          bind:this={field}
          class="input w-full"
          rows="3"
          maxlength={MAX}
          placeholder={t('clips.prompt.example')}
          aria-describedby="cut-prompt-hint"
          bind:value={prompt}></textarea>
        {@render count(prompt)}
        <p id="cut-prompt-hint" class="text-fg-muted text-xs">{t('clips.prompt.hint')}</p>
      </div>
      {#if files.length > 1}
        <section aria-labelledby="cut-prompt-own" class="flex flex-col gap-2">
          <h3 id="cut-prompt-own" class="font-medium">{t('clips.prompt.own')}</h3>
          <p class="text-fg-muted text-xs">{t('clips.prompt.own_hint')}</p>
          <ul class="flex flex-col gap-2">
            {#each files as file, i (file)}
              <li class="border-line flex flex-col gap-2 rounded-lg border px-3 py-2">
                <div class="flex items-center gap-3">
                  <span class="min-w-0 flex-1 truncate" title={file}>{name(file)}</span>
                  {#if own[file] === undefined}
                    <button
                      type="button"
                      class="text-accent-text shrink-0 text-xs underline"
                      aria-label={t('clips.prompt.own_add_for', { name: name(file) })}
                      onclick={() => (own[file] = '')}
                    >
                      {t('clips.prompt.own_add')}
                    </button>
                  {/if}
                </div>
                {#if own[file] !== undefined}
                  <textarea
                    id="cut-prompt-{i}"
                    class="input w-full"
                    rows="2"
                    maxlength={MAX}
                    {@attach (el) => el.focus()}
                    aria-label={t('clips.prompt.own_for', { name: name(file) })}
                    bind:value={own[file]}></textarea>
                  {@render count(own[file] ?? '')}
                {/if}
              </li>
            {/each}
          </ul>
        </section>
      {/if}
      {#if error}
        <p role="alert" class="text-danger break-words">{error}</p>
      {/if}
    </div>
    <footer class="border-line flex items-center gap-3 border-t px-5 py-3">
      <p class="text-fg-muted flex-1 text-xs">{t('clips.prompt.tokens')}</p>
      <button type="button" class="btn-secondary" onclick={() => dialog?.close()}>
        {t('clips.prompt.cancel')}
      </button>
      <button type="submit" class="btn-primary" disabled={sending}>
        {t('clips.prompt.start')}
      </button>
    </footer>
  </form>
</dialog>
