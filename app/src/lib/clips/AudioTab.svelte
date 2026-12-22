<script lang="ts">
  // The Audio tab of the editor: the clip's music and its volume (#223, #260) and sound effects.
  import type { ReviewClip } from '../api';
  import { t } from '../i18n/index.svelte';
  import { listen } from './listen.svelte';
  import MusicSelect from './MusicSelect.svelte';
  import SfxList from './SfxList.svelte';

  let {
    music = $bindable(),
    musicLufs = $bindable(),
    musicOffset = $bindable(),
    addAt,
    effects = $bindable(),
    defaultLufs,
    musicVolume,
    tracks,
    effectNames,
    paths,
  }: {
    music: { name: string; none: boolean };
    /** The clip's own music loudness; null takes the setting. */
    musicLufs: number | null;
    /** Second of the track the music starts at (#314). */
    musicOffset: number;
    /** Where a new effect goes: the playhead, in seconds from the clip's start. */
    addAt: number;
    effects: ReviewClip['sfx'];
    defaultLufs: number;
    /** The loudness as a player volume, for listening (#321). */
    musicVolume: number;
    tracks: string[];
    effectNames: string[];
    /** File of each track and effect. */
    paths: Record<string, string>;
  } = $props();

  // Leaving the tab or the editor stops a track that is playing: its stop button goes away too.
  $effect(() => () => listen.stop());
</script>

<MusicSelect
  music={music.name}
  noMusic={music.none}
  {tracks}
  {paths}
  volume={musicVolume}
  onchange={(name, none) => {
    if (name !== music.name) musicOffset = 0; // chosen for the other track
    music = { name, none };
  }}
/>
{#if !music.none}
  <div class="flex flex-col gap-1 text-xs">
    <span class="text-fg-muted" aria-hidden="true">{t('clips.edit.music_volume')}</span>
    <span class="flex items-center gap-2">
      <input
        type="range"
        aria-label={t('clips.edit.music_volume')}
        class="w-64"
        min="-45"
        max="-15"
        step="1"
        value={musicLufs ?? defaultLufs}
        oninput={(e) => (musicLufs = Number(e.currentTarget.value))}
      />
      <span class="text-fg-muted tabular-nums">
        {musicLufs ?? defaultLufs} LUFS{musicLufs === null
          ? ` (${t('clips.edit.music_volume_default')})`
          : ''}
      </span>
      {#if musicLufs !== null}
        <button type="button" class="btn-secondary px-2" onclick={() => (musicLufs = null)}>
          {t('clips.edit.music_volume_reset')}
        </button>
      {/if}
    </span>
  </div>
{/if}
{#if music.name}
  <label class="flex items-center gap-2 text-xs">
    <span class="text-fg-muted">{t('clips.music.offset')}</span>
    <input
      class="input w-20 font-mono"
      type="number"
      min="0"
      max="3600"
      step="0.5"
      value={musicOffset}
      onchange={(e) => {
        const at = Math.min(Math.max(e.currentTarget.valueAsNumber || 0, 0), 3600);
        musicOffset = Math.round(at * 100) / 100;
        e.currentTarget.value = String(musicOffset);
      }}
    />
    <span class="text-fg-muted">s</span>
  </label>
{/if}
<SfxList {effects} names={effectNames} {paths} {addAt} onchange={() => (effects = [...effects])} />
