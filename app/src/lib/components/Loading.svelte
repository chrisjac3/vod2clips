<script lang="ts">
  // Shown by a view or wizard step until its first load has finished (#146), so no empty count,
  // default choice or connect form appears before the real data.
  import { LoaderCircle } from '@lucide/svelte';

  import { t } from '../i18n/index.svelte';

  let { label }: { label?: string } = $props();
</script>

<p role="status" class="text-fg-muted flex items-center gap-2 text-sm">
  <LoaderCircle size={16} class="animate-spin motion-reduce:animate-none" aria-hidden="true" />
  {label ?? t('app.loading')}
</p>
