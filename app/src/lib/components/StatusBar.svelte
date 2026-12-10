<script lang="ts">
  import { t } from '../i18n/index.svelte';

  export interface Job {
    title: string;
    pct: number;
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
      <div
        role="progressbar"
        aria-label={job.title}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(job.pct)}
        class="bg-surface-2 h-1.5 w-48 overflow-hidden rounded-full"
      >
        <div
          class="bg-accent h-full transition-[width] motion-reduce:transition-none"
          style:width="{job.pct}%"
        ></div>
      </div>
      <span class="text-fg-muted tabular-nums">
        {t('status.progress', { pct: Math.round(job.pct) })}
      </span>
    {:else}
      <span class="bg-fg-muted size-2 rounded-full" aria-hidden="true"></span>
      <span class="text-fg-muted">{t('status.idle')}</span>
    {/if}
  </div>
</header>
