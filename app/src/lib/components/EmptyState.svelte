<script lang="ts">
  import type { Component } from 'svelte';

  let {
    icon: Icon,
    title,
    body,
    action,
  }: {
    icon: Component<{ size?: number; 'aria-hidden'?: 'true' }>;
    title: string;
    body: string;
    action?: { label: string; run: () => void } | undefined;
  } = $props();
</script>

<section
  class="border-line bg-surface mx-auto flex max-w-lg flex-col items-center gap-3 rounded-(--radius-card) border px-8 py-10 text-center"
>
  <div class="bg-surface-2 text-accent-text rounded-full p-3">
    <Icon aria-hidden="true" size={24} />
  </div>
  <h2 class="text-fg text-base font-semibold">{title}</h2>
  <p class="text-fg-muted text-sm">{body}</p>
  {#if action}
    <button
      type="button"
      onclick={action.run}
      class="bg-accent text-accent-fg mt-2 rounded-lg px-4 py-2 text-sm font-medium transition-opacity hover:opacity-90"
    >
      {action.label}
    </button>
  {/if}
</section>
