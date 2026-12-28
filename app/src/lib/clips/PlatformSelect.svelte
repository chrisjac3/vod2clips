<script lang="ts">
  // Whose safe zone the previews show (#326), remembered on this computer.
  import { t } from '../i18n/index.svelte';
  import { PLATFORM_IDS, PLATFORMS, storePlatform, type PlatformId } from './edit/platforms';
  import { tooltip } from '../components/tooltip';

  let { value = $bindable() }: { value: PlatformId | '' } = $props();
</script>

<select
  class="input py-1 text-xs"
  {@attach tooltip(t('clips.platform.help'))}
  bind:value
  onchange={() => storePlatform(value)}
>
  <option value="">{t('clips.platform.none')}</option>
  {#each PLATFORM_IDS as id (id)}
    <option value={id}>{PLATFORMS[id].name}</option>
  {/each}
</select>
