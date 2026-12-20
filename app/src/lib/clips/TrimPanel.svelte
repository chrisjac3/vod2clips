<script lang="ts">
  // Edit a finished clip and render it again: its times (#128, #172), its hook and its subtitles
  // with a live preview (#131), on a timeline with a player that plays the edit unrendered (#292).
  // The edits go into the VOD's selection, then only this clip is rendered; a deleted VOD is
  // fetched as a section only. Laid out as a workspace (#297): a large monitor, a side panel with
  // tabs, and the timeline across the full width at the bottom.
  import { Keyboard, Redo2, Undo2 } from '@lucide/svelte';
  import { onMount, untrack, type Snippet } from 'svelte';

  import {
    assetNames,
    assetPaths,
    assetsApi,
    errorText,
    reviewApi,
    setupApi,
    vodsApi,
    type ClipItem,
    type ReviewClip,
    type ReviewWord,
  } from '../api';
  import { previewFonts } from '../fonts.svelte';
  import { t } from '../i18n/index.svelte';
  import HookPreview from '../settings/HookPreview.svelte';
  import SubtitlePreview from '../settings/SubtitlePreview.svelte';
  import {
    formatTime,
    moveWord,
    parseTime,
    retext,
    subtitleChunks,
    wordsText,
  } from '../vods/review';
  import ClipMonitor from './ClipMonitor.svelte';
  import { EditHistory } from './edit/history';
  import { listen } from './listen.svelte';
  import MusicSelect from './MusicSelect.svelte';
  import SfxList from './SfxList.svelte';
  import ShortcutsDialog from './ShortcutsDialog.svelte';
  import TrimTimeline from './TrimTimeline.svelte';
  import { loadWaveform, type Waveform } from './edit/waveform';

  let {
    clip,
    dirty = $bindable(false),
    details,
  }: {
    clip: ClipItem;
    /** There are edits that were not sent to the renderer yet. */
    dirty?: boolean;
    /** The rendered clip and its export, shown in the Clip tab. */
    details?: Snippet;
  } = $props();

  const TABS = ['clip', 'text', 'audio'] as const;
  type Tab = (typeof TABS)[number];
  let tab = $state<Tab>('clip');
  /** Arrow keys move between the tabs, as in a tab list. */
  function tabKey(e: KeyboardEvent) {
    const shown: readonly Tab[] = stored ? TABS : TABS.filter((x) => x !== 'audio');
    const by = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (!by) return;
    e.preventDefault();
    tab = shown[(shown.indexOf(tab) + by + shown.length) % shown.length] ?? 'clip';
    document.getElementById(`edit-tab-${tab}`)?.focus();
  }

  // svelte-ignore state_referenced_locally (the parent keys this panel by clip)
  let start = $state(clip.start);
  // svelte-ignore state_referenced_locally
  let end = $state(clip.end);
  const startText = $derived(formatTime(start));
  const endText = $derived(formatTime(end));
  let limits = $state<{ min: number; max: number } | null>(null);
  let busy = $state(false);
  let error = $state('');
  let notice = $state('');
  /** The clip as stored in the selection, for its subtitle words. */
  let stored = $state<ReviewClip | null>(null);
  /** Ranges cut out by hand (#261); start as stored. */
  let removed = $state<[number, number][]>([]);
  /** Split points on the timeline (#301); only while the editor is open. */
  let splits = $state<number[]>([]);
  /** Centres of hook and subtitles moved by hand (#225); null takes the settings. */
  let hookY = $state<number | null>(null);
  let subtitleY = $state<number | null>(null);
  // svelte-ignore state_referenced_locally
  let hook = $state(clip.hook);
  let text = $state('');
  /** The subtitle words with their edited times; a change of the text comes on top. */
  let timed = $state.raw<ReviewWord[]>([]);
  let pipeline = $state<Record<string, unknown>>({});
  /** Where the timeline's playhead is, in VOD seconds; the previews show the moment there. */
  // svelte-ignore state_referenced_locally
  let playhead = $state(clip.start);
  let playing = $state(false);
  /** The music as chosen here (#223); starts as stored. */
  let music = $state({ name: '', none: false });
  /** The clip's own music loudness (#260); null takes the setting. */
  let musicLufs = $state<number | null>(null);
  let tracks = $state<string[]>([]);
  let effectNames = $state<string[]>([]);
  let paths = $state<Record<string, string>>({});
  /** The sound effects as edited here (#223); start as stored. */
  let effects = $state<ReviewClip['sfx']>([]);

  onMount(async () => {
    void previewFonts.refresh();
    assetsApi
      .list()
      .then((view) => {
        tracks = assetNames(view, 'music');
        effectNames = assetNames(view, 'sfx');
        paths = assetPaths(view);
      })
      .catch(() => {}); // the stored track still shows
    try {
      pipeline = (await setupApi.settingsLoad()).config.pipeline as Record<string, unknown>;
      limits = {
        min: Number(pipeline['clip_min_seconds'] ?? 0),
        max: Number(pipeline['clip_max_seconds'] ?? 0),
      };
    } catch {
      limits = null; // the core checks the limits again
    }
    try {
      stored = (await reviewApi.load(clip.vod_id))[clip.index - 1] ?? null;
      useWords(stored?.words ?? []);
      removed = $state.snapshot(stored?.removed ?? []) as [number, number][];
      splits = [];
      hookY = stored?.hook_y ?? null;
      subtitleY = stored?.subtitle_y ?? null;
      music = { name: stored?.music ?? '', none: !!stored?.no_music };
      musicLufs = stored?.music_lufs ?? null;
      effects = $state.snapshot(stored?.sfx ?? []);
    } catch {
      stored = null; // the text fields stay hidden; the times can still be changed
    }
    history.reset(snapshot());
    ready = true;
  });

  // Undo and redo (#296): every edit is a snapshot; a drag or typing in one field is one step.
  const snapshot = () => ({
    start,
    end,
    removed,
    splits,
    hook,
    text,
    timed,
    hookY,
    subtitleY,
    music,
    musicLufs,
    effects,
  });
  type Snapshot = ReturnType<typeof snapshot>;
  const history = new EditHistory<Snapshot>(snapshot());
  let ready = $state(false);
  let canUndo = $state(false);
  let canRedo = $state(false);
  let panel: HTMLElement | undefined = $state();
  /** Counts pointer presses in the editor; a press is one step however far it drags. */
  let press = 0;
  let pressing = false;
  /** Typing in one text field is one step until something else changes. */
  const fieldIds = new WeakMap<Element, number>();
  let fields = 0;

  function group(): string | undefined {
    if (pressing) return `press ${press}`;
    const el = document.activeElement;
    if (!isTextField(el)) return undefined;
    if (!fieldIds.has(el)) fieldIds.set(el, ++fields);
    return `field ${fieldIds.get(el)}`;
  }

  /** The panel's own events; listened for on the window so the section stays a plain region. */
  const inPanel = (e: Event) => e.target instanceof Node && !!panel?.contains(e.target);

  function isTextField(el: Element | null | undefined): el is HTMLElement {
    if (el instanceof HTMLTextAreaElement) return true;
    return el instanceof HTMLInputElement && ['text', 'search', ''].includes(el.type);
  }

  $effect(() => {
    const now = snapshot();
    if (!ready) return;
    untrack(() => {
      history.record(now, group());
      canUndo = history.canUndo;
      canRedo = history.canRedo;
    });
  });

  function restore(s: Snapshot | null) {
    if (!s) return;
    ({
      start,
      end,
      removed,
      splits,
      hook,
      text,
      timed,
      hookY,
      subtitleY,
      music,
      musicLufs,
      effects,
    } = s);
    canUndo = history.canUndo;
    canRedo = history.canRedo;
  }

  let monitor: ClipMonitor | undefined = $state();
  let timeline: TrimTimeline | undefined = $state();
  let shortcuts: ShortcutsDialog | undefined = $state();

  // What happens where (#304): the sound once the preview is loaded, and the chat.
  let wave = $state<Waveform | null>(null);
  let chat = $state<{ from: number; counts: number[] } | null>(null);
  let preview = $state<{ src: string; offset: number } | null>(null);
  async function showWave(src: string, offset: number) {
    preview = { src, offset };
    wave = await loadWaveform(src, offset);
  }
  onMount(() => {
    const from = Math.floor(Math.max(0, clip.start - 30));
    reviewApi
      .chatActivity(clip.vod_id, from, sourceEnd ?? clip.end + 30)
      .then((counts) => (chat = { from, counts }))
      .catch(() => {}); // the timeline works without it
  });

  /** Undo and redo, and the editor keys (#303): anywhere in the panel, but not in a field. */
  function shortcut(e: KeyboardEvent) {
    if (!inPanel(e) || e.defaultPrevented) return;
    const target = e.target as Element;
    const mod = e.ctrlKey || e.metaKey;
    const key = e.key.toLowerCase();
    if (mod && !e.altKey && (key === 'z' || key === 'y')) {
      if (isTextField(target)) return; // the field's own undo
      restore(key === 'z' && !e.shiftKey ? history.undo() : history.redo());
    } else if (target.closest('input, textarea, select, [contenteditable="true"]')) {
      return;
    } else if (timeline?.key(e)) {
      // a timeline key
    } else if (mod || e.altKey) {
      return;
    } else if (key === ' ') {
      monitor?.toggle();
    } else if (key === 'l') {
      monitor?.forward();
    } else if (key === 'k') {
      monitor?.stop();
    } else if (key === 'j') {
      monitor?.stop();
      playhead = Math.max(0, clip.start - 30, playhead - 1);
    } else if (e.key === '?') {
      shortcuts?.open();
    } else {
      return;
    }
    e.preventDefault();
  }

  const subtitles = $derived((pipeline['subtitles'] ?? {}) as Record<string, unknown>);
  const title = $derived((pipeline['title_overlay'] ?? {}) as Record<string, unknown>);
  const splitHeight = $derived(Number(pipeline['split_cam_height'] ?? 620));
  const subtitleFont = $derived(previewFonts.file(String(subtitles['font'] ?? '')));
  const hookFont = $derived(previewFonts.hook(String(title['font'] ?? '')));
  $effect(() => {
    void previewFonts.use(subtitleFont);
    void previewFonts.use(hookFont);
  });
  const words = $derived(text === wordsText(timed) ? timed : retext(timed, text, start, end));
  const chunks = $derived(
    subtitleChunks(words, Math.max(1, Number(subtitles['words_per_chunk'] ?? 2))),
  );
  /** The part of the subtitles at the playhead, else the last one before it. */
  const shownChunk = $derived(
    chunks.reduce((n, c, i) => ((c[0]?.start ?? 0) <= playhead ? i : n), 0),
  );
  /** The part shown in the live preview: none between parts. */
  const liveChunk = $derived(
    chunks.find((c) => playhead >= (c[0]?.start ?? 0) && playhead < (c.at(-1)?.end ?? 0) + 0.15),
  );
  const goToChunk = (n: number) => (playhead = chunks[n]?.[0]?.start ?? playhead);
  /** Index of the first word of the shown chunk. */
  const firstWord = $derived(chunks.slice(0, shownChunk).reduce((n, c) => n + c.length, 0));
  const defaultLufs = $derived(
    Number(((pipeline['audio'] ?? {}) as Record<string, unknown>)['music_lufs'] ?? -30),
  );
  /** The music loudness as a player volume, for the monitor and for listening (#321). */
  const musicVolume = $derived(Math.min(1, 10 ** (((musicLufs ?? defaultLufs) + 14) / 20)));
  const musicChanged = $derived(
    !!stored &&
      (music.name !== (stored.music ?? '') ||
        music.none !== !!stored.no_music ||
        musicLufs !== (stored.music_lufs ?? null)),
  );
  const sfxChanged = $derived(
    !!stored && JSON.stringify(effects) !== JSON.stringify(stored.sfx ?? []),
  );
  const wordsChanged = $derived(
    !!stored && JSON.stringify(words) !== JSON.stringify(stored.words ?? []),
  );

  const round1 = (x: number) => Math.round(x * 10) / 10;
  const length = $derived(round1(end - start));
  /** The cuts inside the clip, as the app stores them. */
  const cutsInside = $derived(
    removed
      .map(([a, b]) => [Math.max(a, start), Math.min(b, end)] as [number, number])
      .filter(([a, b]) => b - a >= 0.2),
  );
  const cutLength = $derived(round1(length - cutsInside.reduce((n, [a, b]) => n + b - a, 0)));
  const heightsChanged = $derived(
    !!stored && (hookY !== (stored.hook_y ?? null) || subtitleY !== (stored.subtitle_y ?? null)),
  );
  const removedChanged = $derived(
    !!stored && JSON.stringify(cutsInside) !== JSON.stringify(stored.removed ?? []),
  );
  const changed = $derived(
    start !== clip.start ||
      end !== clip.end ||
      hook.trim() !== clip.hook.trim() ||
      wordsChanged ||
      musicChanged ||
      sfxChanged ||
      removedChanged ||
      heightsChanged,
  );
  /** The edits as text, to tell whether they are the ones already queued. */
  const edits = $derived(
    JSON.stringify([
      start,
      end,
      hook.trim(),
      words,
      music,
      musicLufs,
      effects,
      cutsInside,
      hookY,
      subtitleY,
    ]),
  );
  let queued = $state('');
  $effect(() => {
    dirty = changed && edits !== queued;
  });
  /** A Twitch clip can only be shortened (#237): its own length, else the rendered end. */
  const sourceEnd = $derived(
    clip.source === 'twitch_clip' ? (stored?.source_seconds ?? clip.end) : undefined,
  );
  const problem = $derived.by(() => {
    if (start < 0 || end <= start) return t('clips.trim.order');
    if (sourceEnd !== undefined && end > sourceEnd + 0.01)
      return t('clips.trim.source', { max: sourceEnd });
    // A Twitch clip may be shorter than the minimum length from the start
    if (limits?.min && sourceEnd === undefined && length < limits.min)
      return t('clips.trim.short', { min: limits.min });
    if (effects.some((s) => s.at >= length)) return t('clips.trim.sfx_outside');
    return '';
  });
  /** Longer than the automatic selection's limit is allowed by hand (#227): only a note. */
  const note = $derived(
    limits?.max && length > limits.max ? t('clips.trim.long', { max: limits.max }) : '',
  );
  // Closing the editor stops a track that is playing; so does leaving the Audio tab, whose stop
  // button goes away with it.
  $effect(() => () => listen.stop());
  $effect(() => {
    if (tab !== 'audio') untrack(() => listen.stop());
  });

  function nudge(edge: 'start' | 'end', by: number) {
    if (edge === 'start') start = Math.max(0, round1(start + by));
    else end = round1(end + by);
  }

  function typed(edge: 'start' | 'end', text: string) {
    const v = parseTime(text);
    if (v === null) return;
    if (edge === 'start') start = v;
    else end = v;
  }

  function useWords(next: ReviewWord[]) {
    timed = next;
    text = wordsText(next);
  }

  /** `input` holds seconds from the clip start; it shows the time the word really got. */
  function moved(i: number, edge: 'start' | 'end', input: HTMLInputElement) {
    useWords(moveWord(words, i, edge, start + input.valueAsNumber, { start, end }));
    input.value = fromStart(words[i]?.[edge] ?? start);
    // A new pause can put the word into another part: keep showing the word.
    playhead = words[i]?.start ?? playhead;
  }
  const fromStart = (seconds: number) => (seconds - start).toFixed(2);

  async function renderAgain() {
    busy = true;
    error = '';
    notice = '';
    const sent = edits;
    try {
      const clips = await reviewApi.load(clip.vod_id);
      const c = clips[clip.index - 1];
      if (!c) throw new Error(t('clips.trim.gone'));
      if (start !== clip.start || end !== clip.end) c.cut_seconds = null;
      if (wordsChanged) {
        c.words = words;
        c.words_edited = true;
      }
      c.start = start;
      c.end = end;
      c.hook = hook.trim();
      if (musicChanged) {
        c.music = music.name;
        c.no_music = music.none;
        c.music_lufs = musicLufs;
      }
      if (sfxChanged) c.sfx = $state.snapshot(effects);
      if (heightsChanged) {
        c.hook_y = hookY;
        c.subtitle_y = subtitleY;
      }
      if (removedChanged) c.removed = $state.snapshot(cutsInside) as [number, number][];
      await reviewApi.save(clip.vod_id, clips);
      await vodsApi.renderClips(clip.vod_id, [clip.index]);
      queued = sent;
      notice = t('clips.trim.queued');
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<svelte:window
  onkeydown={shortcut}
  onpointerdowncapture={(e) => {
    if (!inPanel(e)) return;
    press += 1;
    pressing = true;
  }}
  onpointerup={() => (pressing = false)}
  onpointercancel={() => (pressing = false)}
/>

<section
  bind:this={panel}
  aria-labelledby="trim-title"
  class="workspace grid h-full min-h-0 gap-x-5 gap-y-3 p-4"
>
  <h3 id="trim-title" class="sr-only">{t('clips.edit.title')}</h3>
  <div class="min-h-0" style:grid-area="monitor">
    <ClipMonitor
      bind:this={monitor}
      onsource={showWave}
      vodId={clip.vod_id}
      index={clip.index}
      {start}
      {end}
      cuts={cutsInside}
      range={{ from: Math.max(0, clip.start - 30), to: sourceEnd ?? clip.end + 30 }}
      {pipeline}
      music={music.none ? null : (paths[music.name] ?? null)}
      volume={musicVolume}
      bind:playhead
      bind:playing
    >
      <div class="relative">
        <HookPreview
          {title}
          {splitHeight}
          family={previewFonts.css(hookFont)}
          text={hook.trim()}
          label=""
          offLabel=""
          background="transparent"
          y={hookY}
        />
        {#if liveChunk}
          <div class="absolute inset-0">
            <SubtitlePreview
              {subtitles}
              {splitHeight}
              family={previewFonts.css(subtitleFont)}
              sample={wordsText(liveChunk)}
              label=""
              offLabel=""
              background="transparent"
              y={subtitleY}
            />
          </div>
        {/if}
      </div>
    </ClipMonitor>
  </div>

  <div class="flex min-w-0 flex-col gap-2" style:grid-area="timeline">
    <div class="flex flex-wrap items-center gap-2 text-xs">
      <button
        type="button"
        class="btn-secondary px-2"
        aria-label={t('clips.edit.undo')}
        title={t('clips.edit.undo_keys')}
        disabled={!canUndo}
        onclick={() => restore(history.undo())}
      >
        <Undo2 size={14} aria-hidden="true" />
      </button>
      <button
        type="button"
        class="btn-secondary px-2"
        aria-label={t('clips.edit.redo')}
        title={t('clips.edit.redo_keys')}
        disabled={!canRedo}
        onclick={() => restore(history.redo())}
      >
        <Redo2 size={14} aria-hidden="true" />
      </button>
      <button
        type="button"
        class="btn-secondary px-2"
        aria-label={t('clips.keys.title')}
        title={t('clips.keys.button')}
        onclick={() => shortcuts?.open()}
      >
        <Keyboard size={14} aria-hidden="true" />
      </button>
      <span class="text-fg-muted tabular-nums">
        {cutsInside.length
          ? t('clips.trim.length_cut', { s: length, cut: cutLength })
          : t('clips.trim.length', { s: length })}
      </span>
      {#if problem}
        <p role="alert" class="text-danger">{problem}</p>
      {:else if note}
        <p class="text-fg-muted">{note}</p>
      {/if}
      <span class="ml-auto"></span>
      {#if error}
        <p role="alert" class="text-danger break-words">{error}</p>
      {/if}
      {#if notice}
        <p role="status" class="text-fg-muted">{notice}</p>
      {/if}
      {#if changed}
        <button
          type="button"
          class="btn-secondary"
          onclick={() => {
            start = clip.start;
            end = clip.end;
            hook = clip.hook;
            useWords(stored?.words ?? []);
            removed = $state.snapshot(stored?.removed ?? []) as [number, number][];
            splits = [];
            hookY = stored?.hook_y ?? null;
            subtitleY = stored?.subtitle_y ?? null;
          }}
        >
          {t('clips.trim.reset')}
        </button>
      {/if}
      <button
        type="button"
        class="btn-primary"
        disabled={!changed || !!problem || busy}
        onclick={renderAgain}
      >
        {t('clips.trim.render')}
      </button>
    </div>
    <TrimTimeline
      bind:this={timeline}
      bind:start
      bind:end
      bind:removed
      bind:splits
      bind:playhead
      marks={words.flatMap((w) => [w.start, w.end])}
      original={clip}
      length={sourceEnd}
      invalid={!!problem}
      chunks={chunks.map((c) => ({
        start: c[0]?.start ?? 0,
        end: c.at(-1)?.end ?? 0,
        text: wordsText(c),
      }))}
      music={music.none ? '' : music.name}
      sfx={effects.map((e) => start + e.at)}
      {wave}
      {chat}
      {preview}
    />
  </div>

  <div class="flex min-h-0 min-w-0 flex-col" style:grid-area="panel">
    <div
      role="tablist"
      aria-label={t('clips.edit.tabs')}
      class="border-line flex gap-1 border-b"
      tabindex="-1"
      onkeydown={tabKey}
    >
      {#each TABS as name (name)}
        {#if name !== 'audio' || stored}
          <button
            type="button"
            role="tab"
            id="edit-tab-{name}"
            aria-selected={tab === name}
            aria-controls="edit-panel"
            tabindex={tab === name ? 0 : -1}
            class="-mb-px border-b-2 px-3 py-1.5 text-sm {tab === name
              ? 'border-accent text-fg'
              : 'text-fg-muted hover:text-fg border-transparent'}"
            onclick={() => (tab = name)}
          >
            {t(`clips.edit.tab.${name}`)}
          </button>
        {/if}
      {/each}
    </div>
    <div
      role="tabpanel"
      id="edit-panel"
      aria-labelledby="edit-tab-{tab}"
      class="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto pt-4 pr-1"
    >
      {#if tab === 'clip'}
        <div class="flex flex-col gap-2">
          <p class="text-fg-muted text-xs">{t('clips.trim.drag')}</p>
          <div class="flex flex-wrap gap-x-8 gap-y-3">
            {#each [{ edge: 'start', label: t(sourceEnd === undefined ? 'clips.trim.start' : 'clips.trim.start_clip'), text: startText }, { edge: 'end', label: t(sourceEnd === undefined ? 'clips.trim.end' : 'clips.trim.end_clip'), text: endText }] as row (row.edge)}
              {@const edge = row.edge as 'start' | 'end'}
              <div class="flex flex-col gap-1">
                <label class="text-fg-muted text-xs" for="trim-{edge}">{row.label}</label>
                <div class="flex items-center gap-1">
                  <button
                    type="button"
                    class="btn-secondary px-2"
                    aria-label={t('clips.trim.earlier', { what: row.label, s: 5 })}
                    onclick={() => nudge(edge, -5)}
                  >
                    −5
                  </button>
                  <button
                    type="button"
                    class="btn-secondary px-2"
                    aria-label={t('clips.trim.earlier', { what: row.label, s: 1 })}
                    onclick={() => nudge(edge, -1)}
                  >
                    −1
                  </button>
                  <input
                    id="trim-{edge}"
                    class="input w-24 px-1 text-center font-mono text-sm"
                    value={row.text}
                    onchange={(e) => typed(edge, e.currentTarget.value)}
                  />
                  <button
                    type="button"
                    class="btn-secondary px-2"
                    aria-label={t('clips.trim.later', { what: row.label, s: 1 })}
                    onclick={() => nudge(edge, 1)}
                  >
                    +1
                  </button>
                  <button
                    type="button"
                    class="btn-secondary px-2"
                    aria-label={t('clips.trim.later', { what: row.label, s: 5 })}
                    onclick={() => nudge(edge, 5)}
                  >
                    +5
                  </button>
                </div>
              </div>
            {/each}
          </div>
        </div>
        {@render details?.()}
      {:else if tab === 'text'}
        <div class="flex flex-wrap items-start gap-6">
          <div class="flex max-w-2xl min-w-64 flex-1 flex-col gap-3">
            <label class="flex flex-col gap-1 text-xs">
              <span class="text-fg-muted">{t('clips.edit.hook')}</span>
              <input class="input text-sm" maxlength="60" bind:value={hook} />
            </label>
            {#if stored}
              <label class="flex flex-col gap-1 text-xs">
                <span class="text-fg-muted">{t('clips.edit.subtitles')}</span>
                <textarea class="input min-h-28 text-sm" bind:value={text}></textarea>
              </label>
            {/if}
            {#if chunks[shownChunk]}
              <fieldset class="flex flex-col gap-1 text-xs">
                <legend class="text-fg-muted pb-1">{t('clips.edit.timing')}</legend>
                {#each chunks[shownChunk] ?? [] as word, n (firstWord + n)}
                  <div class="flex items-center gap-2">
                    <span class="text-fg min-w-0 flex-1 truncate">{word.word.trim()}</span>
                    {#each ['start', 'end'] as const as edge (edge)}
                      <input
                        type="number"
                        step="0.05"
                        class="input w-20 text-center font-mono text-xs"
                        aria-label={t(`clips.edit.word_${edge}`, { word: word.word.trim() })}
                        value={fromStart(word[edge])}
                        onchange={(e) => moved(firstWord + n, edge, e.currentTarget)}
                      />
                    {/each}
                  </div>
                {/each}
              </fieldset>
            {/if}
          </div>
          <div class="flex flex-wrap items-start gap-3">
            <div class="flex flex-col items-center gap-1">
              <HookPreview
                {title}
                {splitHeight}
                family={previewFonts.css(hookFont)}
                text={hook.trim()}
                label={t('clips.edit.hook_preview')}
                offLabel={t('settings.hook_preview.off')}
                bind:y={hookY}
                moveLabel={stored ? t('clips.edit.hook_height') : ''}
              />
              {#if hookY !== null}
                <button
                  type="button"
                  class="btn-secondary px-2 text-xs"
                  onclick={() => (hookY = null)}
                >
                  {t('clips.edit.hook_height_reset')}
                </button>
              {/if}
            </div>
            {#if stored}
              <div class="flex flex-col items-center gap-1">
                <SubtitlePreview
                  {subtitles}
                  {splitHeight}
                  family={previewFonts.css(subtitleFont)}
                  sample={wordsText(chunks[shownChunk] ?? [])}
                  label={t('clips.edit.subtitle_preview')}
                  offLabel={t('settings.preview.off')}
                  bind:y={subtitleY}
                  moveLabel={t('clips.edit.subtitle_height')}
                />
                {#if subtitleY !== null}
                  <button
                    type="button"
                    class="btn-secondary px-2 text-xs"
                    onclick={() => (subtitleY = null)}
                  >
                    {t('clips.edit.subtitle_height_reset')}
                  </button>
                {/if}
                <div class="flex items-center gap-2 text-xs">
                  <button
                    type="button"
                    class="btn-secondary px-2"
                    aria-label={t('clips.edit.chunk_prev')}
                    disabled={shownChunk === 0}
                    onclick={() => goToChunk(shownChunk - 1)}
                  >
                    ‹
                  </button>
                  <span class="text-fg-muted tabular-nums">
                    {t('clips.edit.chunk', { n: shownChunk + 1, of: chunks.length })}
                  </span>
                  <button
                    type="button"
                    class="btn-secondary px-2"
                    aria-label={t('clips.edit.chunk_next')}
                    disabled={shownChunk >= chunks.length - 1}
                    onclick={() => goToChunk(shownChunk + 1)}
                  >
                    ›
                  </button>
                </div>
              </div>
            {/if}
          </div>
        </div>
      {:else if stored}
        <MusicSelect
          music={music.name}
          noMusic={music.none}
          {tracks}
          {paths}
          volume={musicVolume}
          onchange={(name, none) => (music = { name, none })}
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
        <SfxList {effects} names={effectNames} {paths} onchange={() => (effects = [...effects])} />
      {/if}
    </div>
  </div>
</section>

<ShortcutsDialog bind:this={shortcuts} />

<style>
  .workspace {
    grid-template-columns: auto minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr) auto;
    grid-template-areas:
      'monitor panel'
      'timeline timeline';
  }
</style>
