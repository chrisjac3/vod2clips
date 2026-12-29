<script lang="ts">
  // The shape of what is loading (#530), in the sizes of the real thing so nothing jumps. It only
  // becomes visible after 150 ms (`skeleton-late`), so a fast load does not flicker.
  import { t } from '../i18n/index.svelte';

  let { shape, label }: { shape: 'cards' | 'rows' | 'fields'; label?: string } = $props();
</script>

<div role="status">
  <span class="sr-only">{label ?? t('app.loading')}</span>
  <div aria-hidden="true" class="skeleton-late" data-shape={shape}>
    {#if shape === 'cards'}
      <div class="bg-surface mb-4 h-[38px] animate-pulse rounded-lg"></div>
      <div class="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-4">
        {#each [1, 2, 3, 4, 5, 6] as i (i)}
          <div class="bg-surface-2 overflow-hidden rounded-lg">
            <div class="bg-surface aspect-[9/16] animate-pulse"></div>
            <div class="flex flex-col gap-2 px-2.5 py-3">
              <div class="bg-line h-3 animate-pulse rounded"></div>
              <div class="bg-line h-2.5 w-2/3 animate-pulse rounded"></div>
            </div>
          </div>
        {/each}
      </div>
    {:else if shape === 'rows'}
      <div class="divide-line divide-y">
        {#each [1, 2, 3, 4, 5, 6] as i (i)}
          <div class="flex h-[37px] items-center gap-6">
            <div class="bg-surface-2 h-3 flex-1 animate-pulse rounded"></div>
            <div class="bg-surface-2 h-3 w-24 animate-pulse rounded"></div>
            <div class="bg-surface-2 h-3 w-16 animate-pulse rounded"></div>
          </div>
        {/each}
      </div>
    {:else}
      <div class="flex gap-8">
        <div class="flex w-44 shrink-0 flex-col gap-3">
          <div class="bg-surface-2 h-9 animate-pulse rounded-lg"></div>
          {#each [1, 2, 3, 4, 5, 6] as i (i)}
            <div class="bg-surface-2 h-4 animate-pulse rounded"></div>
          {/each}
        </div>
        <div class="flex flex-1 flex-col gap-8 pt-2">
          {#each [1, 2, 3, 4, 5] as i (i)}
            <div class="grid grid-cols-[minmax(0,16rem)_minmax(0,1fr)] gap-x-6">
              <div class="bg-surface-2 h-3 w-32 animate-pulse rounded"></div>
              <div class="bg-surface-2 h-9 max-w-md animate-pulse rounded-lg"></div>
            </div>
          {/each}
        </div>
      </div>
    {/if}
  </div>
</div>
