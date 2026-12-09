<script lang="ts">
  import { Clapperboard } from '@lucide/svelte';

  import { appTitle } from './lib/app-info';
</script>

<main class="flex h-full items-center justify-center gap-3">
  <Clapperboard aria-hidden="true" size={28} />
  <h1 class="text-2xl font-semibold">{appTitle()}</h1>
</main>
