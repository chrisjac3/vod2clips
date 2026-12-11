<script lang="ts">
  // Which clip the previews draw on (#165); the choice is stored as `app.preview_clip`.
  import type { ClipItem } from '../api';
  import { i18n, t } from '../i18n/index.svelte';
  import { clipKey, NO_CLIP } from './preview-clip';

  let {
    clips,
    value,
    onchange,
  }: {
    /** Clips with a frame, newest first. */
    clips: ClipItem[];
    value: string;
    onchange: (value: string) => void;
  } = $props();

  const date = $derived(new Intl.DateTimeFormat(i18n.locale, { dateStyle: 'short' }));
</script>

<label class="flex flex-col gap-1 text-xs">
  <span class="text-fg-muted">{t('settings.preview_clip.label')}</span>
  <select
    class="border-line bg-surface-2 text-fg rounded-md border px-2 py-1 text-sm"
    {value}
    onchange={(e) => onchange(e.currentTarget.value)}
  >
    <option value="">{t('settings.preview_clip.newest')}</option>
    {#each clips as clip (clipKey(clip))}
      <option value={clipKey(clip)}>{clip.title} · {date.format(clip.created_at)}</option>
    {/each}
    <option value={NO_CLIP}>{t('settings.preview_clip.none')}</option>
  </select>
</label>
