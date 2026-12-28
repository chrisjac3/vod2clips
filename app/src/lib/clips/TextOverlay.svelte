<script lang="ts">
  // Hook and subtitles over the monitor's video, moved up and down right there (#225, #305).
  import { previewFonts } from '../fonts.svelte';
  import { t } from '../i18n/index.svelte';
  import HookPreview from '../settings/HookPreview.svelte';
  import SubtitlePreview from '../settings/SubtitlePreview.svelte';

  let {
    pipeline,
    hook,
    subtitle,
    spoken,
    faded = false,
    hookY = $bindable(),
    subtitleY = $bindable(),
    movable,
  }: {
    pipeline: Record<string, unknown>;
    hook: string;
    /** The words shown now; empty draws none. */
    subtitle: string;
    /** Index of the word spoken now, which is highlighted. */
    spoken?: number | undefined;
    /** The words are not spoken at the playhead, only shown to place them. */
    faded?: boolean;
    /** Centres moved by hand; null takes the settings. */
    hookY: number | null;
    subtitleY: number | null;
    movable: boolean;
  } = $props();

  const subtitles = $derived((pipeline['subtitles'] ?? {}) as Record<string, unknown>);
  const title = $derived((pipeline['title_overlay'] ?? {}) as Record<string, unknown>);
  const splitHeight = $derived(Number(pipeline['split_cam_height'] ?? 620));
  const subtitleFont = $derived(previewFonts.file(String(subtitles['font'] ?? '')));
  const hookFont = $derived(previewFonts.hook(String(title['font'] ?? '')));
  $effect(() => {
    void previewFonts.use(subtitleFont);
    void previewFonts.use(hookFont);
  });
</script>

{#if hook && title['enabled'] !== false}
  <div class="absolute top-0 left-0">
    <HookPreview
      {title}
      {splitHeight}
      family={previewFonts.css(hookFont)}
      text={hook}
      label={t('clips.edit.hook_preview')}
      offLabel=""
      background="transparent"
      bind:y={hookY}
      moveLabel={movable ? t('clips.edit.hook_height') : ''}
    />
  </div>
{/if}
{#if subtitle && subtitles['enabled'] !== false}
  <div class="absolute top-0 left-0 {faded ? 'opacity-60' : ''}">
    <SubtitlePreview
      {subtitles}
      {splitHeight}
      family={previewFonts.css(subtitleFont)}
      sample={subtitle}
      {spoken}
      label={t('clips.edit.subtitle_preview')}
      offLabel=""
      background="transparent"
      bind:y={subtitleY}
      moveLabel={movable ? t('clips.edit.subtitle_height') : ''}
    />
  </div>
{/if}
