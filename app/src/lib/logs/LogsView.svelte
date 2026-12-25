<script lang="ts">
  import { ScrollText } from '@lucide/svelte';
  import { onMount } from 'svelte';

  import { errorText, logsApi, type LogLevel, type LogPage } from '../api';
  import EmptyState from '../components/EmptyState.svelte';
  import { t } from '../i18n/index.svelte';

  const LEVELS = ['all', 'info', 'warn', 'error'] as const;

  let query = $state('');
  let level = $state<(typeof LEVELS)[number]>('all');
  let page = $state<LogPage | null>(null);
  let error = $state('');
  let notice = $state('');
  let busy = $state(false);
  let list = $state<HTMLElement | null>(null);

  let seq = 0;
  async function load() {
    const mine = ++seq;
    busy = true;
    try {
      const next = await logsApi.search(query, level === 'all' ? null : level);
      if (mine !== seq) return; // an older search finished after a newer one
      page = next;
      error = '';
      // Newest lines are at the bottom, like a terminal.
      queueMicrotask(() => {
        if (list) list.scrollTop = list.scrollHeight;
      });
    } catch (e) {
      if (mine === seq) error = errorText(e);
    } finally {
      if (mine === seq) busy = false;
    }
  }

  // Search while typing, but not on every key.
  let timer: ReturnType<typeof setTimeout> | undefined;
  function schedule() {
    clearTimeout(timer);
    timer = setTimeout(() => void load(), 250);
  }

  async function exportZip() {
    error = '';
    notice = '';
    try {
      const path = await logsApi.exportZip();
      if (path) notice = t('logs.exported', { path });
    } catch (e) {
      error = errorText(e);
    }
  }

  async function openFolder() {
    try {
      await logsApi.openFolder();
    } catch (e) {
      error = errorText(e);
    }
  }

  const tone: Record<LogLevel, string> = {
    trace: 'text-fg-muted',
    debug: 'text-fg-muted',
    info: 'text-fg',
    warn: 'text-warning',
    error: 'text-danger',
  };

  const empty = $derived(page !== null && page.total === 0 && !query && level === 'all');

  onMount(() => {
    void load();
    return () => clearTimeout(timer);
  });
</script>

<div class="flex flex-1 flex-col gap-4 min-h-0">
  <div class="flex flex-wrap items-center gap-2">
    <label class="sr-only" for="log-query">{t('logs.search')}</label>
    <input
      id="log-query"
      type="search"
      class="border-line bg-surface text-fg min-w-60 flex-1 rounded-lg border px-3 py-2 text-sm"
      placeholder={t('logs.search')}
      bind:value={query}
      oninput={schedule}
    />
    <label class="sr-only" for="log-level">{t('logs.level')}</label>
    <select
      id="log-level"
      class="border-line bg-surface text-fg rounded-lg border px-3 py-2 text-sm"
      bind:value={level}
      onchange={() => void load()}
    >
      {#each LEVELS as l (l)}
        <option value={l}>{t(`logs.level.${l}`)}</option>
      {/each}
    </select>
    <button type="button" class="btn-secondary" disabled={busy} onclick={() => void load()}>
      {t('logs.reload')}
    </button>
    <button type="button" class="btn-secondary" onclick={openFolder}>{t('logs.open')}</button>
    <button type="button" class="btn-primary" onclick={exportZip}>{t('logs.export')}</button>
  </div>
  <p class="text-fg-muted -mt-2 text-xs">{t('logs.export_hint')}</p>

  {#if error}
    <p role="alert" class="text-danger text-sm break-words">{error}</p>
  {:else if notice}
    <p role="status" class="text-fg-muted text-sm break-all">{notice}</p>
  {/if}

  {#if empty}
    <EmptyState icon={ScrollText} title={t('view.logs.empty')} body={t('view.logs.body')} />
  {:else if page}
    <p class="text-fg-muted text-xs" aria-live="polite">
      {page.total > page.lines.length
        ? t('logs.count_cut', { n: page.total, shown: page.lines.length })
        : t('logs.count', { n: page.total })}
    </p>
    <ol
      bind:this={list}
      aria-label={t('nav.logs')}
      class="border-line bg-surface min-h-40 flex-1 overflow-auto rounded-lg border p-3 font-mono text-xs leading-5"
    >
      {#each page.lines as line, i (i)}
        <li
          class="break-all whitespace-pre-wrap {line.level ? tone[line.level] : 'text-fg-muted'}"
          title={line.file}
        >
          {line.text}
        </li>
      {/each}
    </ol>
  {/if}
</div>
