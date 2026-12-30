<script lang="ts">
  import { t } from '../i18n/index.svelte';
  import ProgressBar from './ProgressBar.svelte';

  export interface Job {
    title: string;
    /** Null while the AI plans an edit: there is nothing to measure (#554). */
    pct: number | null;
  }

  let { job = null }: { job?: Job | null } = $props();
</script>

<header
  class="border-line bg-surface flex h-11 shrink-0 items-center gap-4 border-b px-4 text-sm"
  aria-label={t('status.label')}
>
  <div role="status" class="flex min-w-0 flex-1 items-center gap-3">
    {#if job}
      <span class="text-fg truncate">{job.title}</span>
      <ProgressBar label={job.title} pct={job.pct} class="bg-surface-2 h-1.5 w-48" />
      {#if job.pct !== null}
        <span class="text-fg-muted tabular-nums">
          {t('status.progress', { pct: Math.round(job.pct) })}
        </span>
      {/if}
    {:else}
      <span class="bg-fg-muted size-2 rounded-full" aria-hidden="true"></span>
      <span class="text-fg-muted">{t('status.idle')}</span>
    {/if}
  </div>
</header>
