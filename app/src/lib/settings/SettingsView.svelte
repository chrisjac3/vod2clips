<script lang="ts">
  import { RotateCcw, Search } from '@lucide/svelte';
  import { convertFileSrc } from '@tauri-apps/api/core';
  import { onDestroy, onMount, tick } from 'svelte';

  import {
    assetsApi,
    clipsApi,
    errorText,
    scheduleApi,
    setupApi,
    type ClipItem,
    type Config,
    type FieldError,
    type SaveError,
  } from '../api';
  import UnsavedGuard from '../components/UnsavedGuard.svelte';
  import Skeleton from '../components/Skeleton.svelte';
  import { t as translate } from '../i18n/index.svelte';
  import { toast } from '../toast.svelte';
  import { en, type MessageKey } from '../i18n/messages';
  import { wizard } from '../wizard/state.svelte';
  import {
    CATEGORIES,
    GROUPS,
    APP_DEFAULTS,
    assToHex,
    belongsTo,
    getPath,
    hexToAss,
    numberProblem,
    setPath,
    shown,
    type Field,
    type Group,
  } from './fields';
  import { previewFonts } from '../fonts.svelte';
  import FontPicker from './FontPicker.svelte';
  import HookPreview from './HookPreview.svelte';
  import { channelName, drawName, loadInfo, type LogoInfo } from './logo';
  import { storedPlatform, type PlatformId } from '../clips/edit/platforms';
  import PlatformSelect from '../clips/PlatformSelect.svelte';
  import SafeZone from '../clips/SafeZone.svelte';
  import LogoPreview from './LogoPreview.svelte';
  import {
    FRAME_WIDTH,
    frameClips,
    framePath,
    previewClip as pickPreviewClip,
  } from './preview-clip';
  import PreviewClipPicker from './PreviewClipPicker.svelte';
  import SubtitlePreview from './SubtitlePreview.svelte';
  import LearnedCard from './LearnedCard.svelte';
  import PreviewsCard from './PreviewsCard.svelte';
  import TikTokCard from './TikTokCard.svelte';
  import YouTubeCard from './YouTubeCard.svelte';
  import { tooltip } from '../components/tooltip';
  import { shakeInvalid } from '../motion';

  /** Whose safe zone the previews show (#326); the same choice as in the clip editor. */
  let platform = $state<PlatformId | ''>(storedPlatform());

  /** Keys built from field paths; the test checks that every one exists. */
  const t = (key: string, vars: Record<string, string | number> = {}) =>
    translate(key as MessageKey, vars);

  let draft = $state<Config | null>(null);
  let baseline = $state('');
  let defaults = $state<Config['pipeline'] | null>(null);
  /** Text as typed in number and list fields, so half-typed values can be shown. */
  let raw = $state<Record<string, string>>({});
  /** Typed numbers that are not allowed (checked here, before the backend sees them). */
  let local = $state<Record<string, { key: string; values?: Record<string, number> }>>({});
  let problems = $state<FieldError[]>([]);
  let error = $state('');
  let saving = $state(false);
  /** The original pipeline's scheduled task exists (asked before turning the daily check on). */
  let legacyTask = $state(false);
  let confirmLegacy = $state(false);

  /** A translated option label when there is one (`settings.<path>.option.<value>`). */
  function optionLabel(path: string, option: string): string {
    const key = `settings.${path}.option.${option}`;
    return key in en ? t(key) : option;
  }

  /** The description of the chosen option; a value set by hand in the settings file has none. */
  function about(prefix: string, option: string): string {
    const key = `${prefix}.${option}`;
    return key in en ? t(key) : t(`${prefix}.custom`);
  }

  let guard = $state<UnsavedGuard>();
  const dirty = $derived(draft !== null && JSON.stringify(draft) !== baseline);
  const localCount = $derived(Object.keys(local).length);
  const allFields = GROUPS.flatMap((g) => g.fields);
  /** Problems no field shows (e.g. the facecam rectangle as a whole). */
  const loose = $derived(problems.filter((p) => !allFields.some((f) => belongsTo(p.path, f))));

  function without<T>(record: Record<string, T>, key: string): Record<string, T> {
    return Object.fromEntries(Object.entries(record).filter(([k]) => k !== key));
  }

  let page = $state<HTMLElement>();
  const id = (path: string) => `set-${path.replaceAll('.', '-')}`;
  const value = (path: string) => (draft ? getPath(draft, path) : undefined);
  const fieldProblem = (f: Field) => problems.find((p) => belongsTo(p.path, f))?.message ?? null;
  /** Fields with a problem, from the backend or typed here. */
  const problemCount = (fields: Field[]) =>
    problems.filter((p) => fields.some((f) => belongsTo(p.path, f))).length +
    fields.filter((f) => local[f.path]).length;
  /** A field with a problem stays visible, even while its switch is off. */
  const visible = (f: Field) =>
    shown(f, value) || fieldProblem(f) !== null || local[f.path] !== undefined;

  /** The category on screen (#218); `?group=<id>` opens the one holding that group. */
  let category = $state(
    CATEGORIES.find((c) =>
      c.groups.some((g) => g.id === new URLSearchParams(location.search).get('group')),
    )?.id ?? 'channel',
  );
  const current = $derived(CATEGORIES.find((c) => c.id === category) ?? CATEGORIES[0]);
  /** Advanced parts the user opened, by group. */
  let advancedOpen = $state<Record<string, boolean>>({});

  function choose(id: string) {
    category = id;
    query = '';
    document.getElementById('main')?.scrollTo?.({ top: 0 });
  }

  function set(path: string, next: unknown) {
    if (draft) setPath(draft as unknown as Record<string, unknown>, path, next);
  }

  /** Font families in the assets and installed on the computer, for the font choice. */
  const families = $derived([
    ...new Set(previewFonts.own.map((f) => f.family).filter((f): f is string => Boolean(f))),
  ]);
  const installedFamilies = $derived(previewFonts.installed.map((f) => f.family));
  const subtitles = $derived(
    (draft ? getPath(draft, 'pipeline.subtitles') : {}) as Record<string, unknown>,
  );
  const titleOverlay = $derived(
    ((draft ? getPath(draft, 'pipeline.title_overlay') : null) ?? {}) as Record<string, unknown>,
  );
  const subtitleFont = $derived(previewFonts.file(String(subtitles['font'] ?? '')));
  /** The chosen hook font, else the first font file directly in the fonts folder, as the core. */
  const hookFont = $derived(previewFonts.hook(String(titleOverlay['font'] ?? '')));

  $effect(() => {
    void previewFonts.use(subtitleFont);
    void previewFonts.use(hookFont);
  });

  /** The logo (#221): its settings, the image's URL and its size and visible rows. */
  const logo = $derived(
    ((draft ? getPath(draft, 'pipeline.overlay') : null) ?? {}) as Record<string, unknown>,
  );
  let logoSrc = $state<string | null>(null);
  let logoInfo = $state<LogoInfo | null>(null);
  const nameLogo = $derived.by(() => {
    if (logo['source'] !== 'name') return null;
    const name = channelName(value('pipeline.channel'), value('pipeline.prompt.channel_name'));
    return drawName(name, String(logo['name_style'] ?? 'outline'), previewFonts.css(hookFont));
  });
  $effect(() => {
    const file = String(logo['file'] ?? '');
    if (!draft || logo['source'] === 'name') return;
    let stale = false;
    assetsApi
      .list()
      .then(async (view) => {
        const rel =
          file && view.files.some((f) => `overlay/${f.name}` === file) ? file : view.active_overlay;
        const src = rel ? convertFileSrc(`${view.dir}/${rel}`) : null;
        const info = src ? await loadInfo(src) : null;
        if (!stale) [logoSrc, logoInfo] = [src, info];
      })
      .catch(() => {
        if (!stale) [logoSrc, logoInfo] = [null, null];
      });
    return () => {
      stale = true;
    };
  });

  function placeLogo(next: { x: number; y: number; width: number }) {
    set('pipeline.overlay.x', next.x);
    set('pipeline.overlay.y', next.y);
    set('pipeline.overlay.width', next.width);
  }

  function logoToSeam() {
    for (const key of ['x', 'y', 'width']) set(`pipeline.overlay.${key}`, undefined);
  }

  /** Clips with a frame for the previews (#165), and the chosen clip's frame as a `data:` URL. */
  let frameSources = $state<ClipItem[]>([]);
  let frame = $state<string | null>(null);
  const previewChoice = $derived(String(value('app.preview_clip') ?? ''));
  const previewClip = $derived(pickPreviewClip(frameSources, previewChoice));
  $effect(() => {
    const path = previewClip ? framePath(previewClip) : null;
    if (!path) {
      frame = null;
      return;
    }
    let stale = false;
    clipsApi.thumbnail(path, FRAME_WIDTH).then(
      (url) => {
        if (!stale) frame = url;
      },
      () => {
        if (!stale) frame = null; // no frame: the plain background
      },
    );
    return () => {
      stale = true;
    };
  });

  async function load() {
    try {
      const [settings, defs] = await Promise.all([
        setupApi.settingsLoad(),
        setupApi.settingsDefaults(),
      ]);
      draft = settings.config;
      baseline = JSON.stringify(settings.config);
      defaults = defs;
      legacyTask = await scheduleApi.status().then(
        (s) => s.legacy_task,
        () => false,
      );
      problems = settings.problems;
      raw = {};
      local = {};
      error = '';
    } catch (e) {
      error = errorText(e);
    }
  }

  // Check the settings as they are typed (debounced); the backend knows the rules across fields.
  let timer: ReturnType<typeof setTimeout> | undefined;
  let checked = 0;
  /** The backend has not answered for the current values yet. */
  let checking = false;
  /** A field left with a new value that shakes if the backend refuses it. */
  let left: HTMLElement | null = null;
  $effect(() => {
    if (!draft) return;
    const snapshot = $state.snapshot(draft) as Config;
    checking = true;
    clearTimeout(timer);
    timer = setTimeout(async () => {
      const ticket = ++checked;
      try {
        const found = await setupApi.settingsValidate(snapshot);
        if (ticket === checked) problems = found;
      } catch (e) {
        if (ticket === checked) error = errorText(e);
      }
      if (ticket !== checked) return;
      checking = false;
      await tick();
      shakeInvalid(left?.parentElement);
      left = null;
    }, 300);
  });
  onDestroy(() => clearTimeout(timer));

  /** A new value was confirmed: shake the field if it is refused, now or once it is checked. */
  function onLeave(e: Event) {
    const field = e.target as HTMLElement;
    if (checking && !Object.keys(local).some((path) => id(path) === field.id)) left = field;
    else shakeInvalid(field.parentElement);
  }

  /** Brings the first refused field on screen, also from another category. */
  async function showRefused() {
    const refused = (f: Field) => fieldProblem(f) !== null;
    const inside = (c: (typeof CATEGORIES)[number]) => c.groups.flatMap((g) => g.fields);
    const home =
      !needle && current && inside(current).some(refused)
        ? current
        : CATEGORIES.find((c) => inside(c).some(refused));
    if (!home) return;
    if (home !== current || needle) choose(home.id);
    await tick();
    const first = inside(home).find(refused);
    if (first) document.getElementById(id(first.path))?.scrollIntoView?.({ block: 'center' });
    shakeInvalid(page);
  }

  function onNumber(f: Field, text: string) {
    raw[f.path] = text;
    const problem = numberProblem(f, text);
    if (problem) {
      local[f.path] = problem;
    } else {
      local = without(local, f.path);
      set(f.path, Number(text));
    }
  }

  function onList(f: Field, text: string) {
    raw[f.path] = text;
    set(
      f.path,
      text
        .split('\n')
        .map((line) => line.trim())
        .filter(Boolean),
    );
  }

  function forget(path: string) {
    raw = without(raw, path);
    local = without(local, path);
  }

  /** A field's default; undefined while the backend's defaults are not loaded. */
  function defaultOf(f: Field): unknown {
    if (f.path.startsWith('app.')) return APP_DEFAULTS[f.path] ?? '';
    return defaults ? getPath({ pipeline: defaults }, f.path) : undefined;
  }

  /**
   * The value differs from the default (#218). An unset value is the default, and fields
   * without a known default never differ.
   */
  function changed(f: Field): boolean {
    const [current, fallback] = [value(f.path), defaultOf(f)];
    if (current === undefined || fallback === undefined) return false;
    return JSON.stringify(current) !== JSON.stringify(fallback);
  }

  function resetOne(f: Field) {
    set(f.path, $state.snapshot(defaultOf(f)));
    forget(f.path);
  }

  function resetGroup(group: Group) {
    if (!defaults) return;
    for (const f of group.fields) resetOne(f);
    if (group.id === 'overlay') logoToSeam(); // placed in the preview, not by a field (#221)
    toast(t('settings.reset_done', { group: t(`settings.group.${group.id}`) }));
  }

  /** Search over labels, explanations and group names, in the current language (#218). */
  let query = $state('');
  const needle = $derived(query.trim().toLocaleLowerCase());
  const found = $derived(
    needle
      ? GROUPS.map((group) => ({
          group,
          fields: group.fields.filter((f) =>
            [t(`settings.${f.path}`), t(`settings.${f.path}.help`), t(`settings.group.${group.id}`)]
              .join('\n')
              .toLocaleLowerCase()
              .includes(needle),
          ),
        })).filter((hit) => hit.fields.length > 0)
      : [],
  );
  /** The groups on screen: the category's, none while searching. */
  const pageGroups = $derived(needle ? [] : (current?.groups ?? []));

  async function pickFolder(f: Field) {
    try {
      const folder = await setupApi.pickFolder();
      if (folder) set(f.path, folder);
    } catch (e) {
      error = errorText(e);
    }
  }

  /** Turning the daily check on while the original task exists needs a yes first. */
  function needsLegacyConfirm(): boolean {
    if (!draft || !legacyTask) return false;
    const before = (JSON.parse(baseline) as Config).app.daily_check ?? 'off';
    const after = draft.app.daily_check ?? 'off';
    return after !== 'off' && after !== before;
  }

  async function save(confirmed = false) {
    if (!draft || localCount) return;
    if (!confirmed && needsLegacyConfirm()) {
      confirmLegacy = true;
      return;
    }
    confirmLegacy = false;
    saving = true;
    try {
      const saved = await setupApi.settingsSave($state.snapshot(draft) as Config);
      draft = saved.config;
      baseline = JSON.stringify(saved.config);
      problems = saved.problems;
      raw = {};
      error = '';
      toast(t('settings.saved'));
    } catch (e) {
      const failure = e as SaveError;
      if (failure?.kind === 'invalid') {
        problems = failure.problems;
        error = t('settings.invalid');
        await showRefused();
      } else {
        error = failure?.kind === 'other' ? failure.message : errorText(e);
      }
    } finally {
      saving = false;
    }
  }

  function discard() {
    draft = JSON.parse(baseline) as Config;
    raw = {};
    local = {};
    error = '';
  }

  onMount(() => {
    void load();
    void previewFonts.refresh();
    clipsApi.list().then(
      (clips) => (frameSources = frameClips(clips)),
      () => (frameSources = []),
    );
  });
</script>

{#snippet platformSelect()}
  <label class="flex flex-col gap-1">
    <span>{t('clips.platform.label')}</span>
    <PlatformSelect bind:value={platform} />
  </label>
{/snippet}

{#snippet resetButton(f: Field)}
  {#if changed(f)}
    <button
      type="button"
      class="press text-accent hover:text-fg mt-0.5 shrink-0 rounded p-0.5"
      {@attach tooltip(t('settings.changed'))}
      aria-label={t('settings.reset_one', { field: t(`settings.${f.path}`) })}
      onclick={() => resetOne(f)}
    >
      <RotateCcw size={14} aria-hidden="true" />
    </button>
  {/if}
{/snippet}

{#snippet field(f: Field)}
  {const problem = $derived(
    local[f.path] ? t(local[f.path]?.key ?? '', local[f.path]?.values ?? {}) : fieldProblem(f),
  )}
  {const describedBy = $derived(
    `${id(f.path)}-help${f.type === 'select' && f.about ? ` ${id(f.path)}-about` : ''}${problem ? ` ${id(f.path)}-err` : ''}`,
  )}
  <div class="grid grid-cols-[minmax(0,16rem)_minmax(0,1fr)] items-start gap-x-6 gap-y-1 py-3">
    {#if f.type === 'bool'}
      <div class="flex items-start gap-1.5">
        <span class="text-fg pt-0.5 text-sm" id="{id(f.path)}-label">
          {t(`settings.${f.path}`)}
        </span>
        {@render resetButton(f)}
      </div>
      <label class="flex items-center gap-2 text-sm">
        <input
          type="checkbox"
          id={id(f.path)}
          checked={value(f.path) === true}
          aria-labelledby="{id(f.path)}-label"
          aria-describedby={describedBy}
          onchange={(e) => set(f.path, e.currentTarget.checked)}
        />
        <span class="text-fg-muted">
          {value(f.path) === true ? t('settings.on') : t('settings.off')}
        </span>
      </label>
    {:else}
      <div class="flex items-start gap-1.5 pt-1.5">
        <label class="text-fg text-sm" for={id(f.path)}>{t(`settings.${f.path}`)}</label>
        {@render resetButton(f)}
      </div>
      <div class="flex items-center gap-2">
        {#if f.type === 'int' || f.type === 'float'}
          <input
            type="number"
            id={id(f.path)}
            class="input w-36"
            value={raw[f.path] ?? String(value(f.path) ?? '')}
            min={f.min}
            max={f.max}
            step={f.type === 'float' ? f.step : 1}
            aria-invalid={problem ? true : undefined}
            aria-describedby={describedBy}
            oninput={(e) => onNumber(f, e.currentTarget.value)}
          />
          {#if f.unit}<span class="text-fg-muted text-sm">{f.unit}</span>{/if}
        {:else if f.type === 'select'}
          {const current = $derived(String(value(f.path) ?? ''))}
          <select
            id={id(f.path)}
            class="input {f.recommended ? 'w-64' : 'w-auto max-w-full min-w-48'}"
            value={current}
            aria-invalid={problem ? true : undefined}
            aria-describedby={describedBy}
            onchange={(e) => set(f.path, e.currentTarget.value)}
          >
            {#each [...new Set([...f.options, current])].filter(Boolean) as option (option)}
              <option value={option}>
                {option === f.recommended
                  ? t('settings.recommended', { option: optionLabel(f.path, option) })
                  : optionLabel(f.path, option)}
              </option>
            {/each}
          </select>
        {:else if f.type === 'list'}
          <textarea
            id={id(f.path)}
            class="input min-h-24 w-full font-mono text-xs"
            value={raw[f.path] ?? ((value(f.path) as string[] | undefined) ?? []).join('\n')}
            aria-invalid={problem ? true : undefined}
            aria-describedby={describedBy}
            oninput={(e) => onList(f, e.currentTarget.value)}></textarea>
        {:else if f.type === 'color'}
          {const ass = $derived(String(value(f.path) ?? '&H00FFFFFF'))}
          <input
            type="color"
            id={id(f.path)}
            class="aria-invalid:ring-danger h-9 w-14 cursor-pointer rounded border-0 bg-transparent aria-invalid:ring-1"
            value={assToHex(ass)}
            aria-invalid={problem ? true : undefined}
            aria-describedby={describedBy}
            oninput={(e) => set(f.path, hexToAss(e.currentTarget.value, ass))}
          />
          <code class="text-fg-muted text-xs">{ass}</code>
        {:else if f.type === 'font'}
          <FontPicker
            id={id(f.path)}
            value={String(value(f.path) ?? '')}
            mine={families}
            installed={installedFamilies}
            autoLabel={f.auto ? t('settings.fonts.auto') : null}
            {describedBy}
            invalid={!!problem}
            onchange={(family) => set(f.path, family)}
          />
        {:else if f.type === 'folder'}
          {const folder = $derived(String(value(f.path) ?? ''))}
          <input
            id={id(f.path)}
            class="input w-full"
            readonly
            value={folder}
            placeholder={t('settings.default_folder')}
            aria-describedby={describedBy}
          />
          <button type="button" class="btn-secondary shrink-0" onclick={() => pickFolder(f)}>
            {t('settings.choose')}
          </button>
          {#if folder}
            <button type="button" class="btn-secondary shrink-0" onclick={() => set(f.path, '')}>
              {t('settings.use_default')}
            </button>
          {/if}
        {:else if f.type === 'time'}
          <input
            id={id(f.path)}
            type="time"
            class="input w-32"
            value={String(value(f.path) ?? '')}
            aria-invalid={problem ? true : undefined}
            aria-describedby={describedBy}
            oninput={(e) => set(f.path, e.currentTarget.value)}
          />
        {:else}
          <input
            id={id(f.path)}
            class="input w-full max-w-md"
            value={String(value(f.path) ?? '')}
            aria-invalid={problem ? true : undefined}
            aria-describedby={describedBy}
            oninput={(e) => set(f.path, e.currentTarget.value)}
          />
        {/if}
      </div>
    {/if}
    <p id="{id(f.path)}-help" class="text-fg-muted col-start-2 text-xs">
      {t(`settings.${f.path}.help`)}
    </p>
    {#if f.type === 'select' && f.about}
      <p id="{id(f.path)}-about" class="text-fg col-start-2 text-xs">
        {about(f.about, String(value(f.path) ?? ''))}
      </p>
    {/if}
    {#if problem}
      <p id="{id(f.path)}-err" class="text-danger col-start-2 text-xs">{problem}</p>
    {/if}
  </div>
{/snippet}

<div class="-mt-14 mb-6 flex justify-end">
  <button type="button" class="btn-secondary" onclick={() => guard?.leave(() => wizard.restart())}>
    {t('view.settings.wizard')}
  </button>
</div>

<UnsavedGuard
  bind:this={guard}
  {dirty}
  canSave={!saving && localCount === 0}
  onsave={() => save()}
/>

{#if error}
  <p role="alert" class="text-danger mb-4 text-sm break-words">{error}</p>
{/if}

{#if !draft && !error}
  <Skeleton shape="fields" />
{:else if draft}
  <div class="content-in flex gap-8 pb-8" bind:this={page} onchange={onLeave}>
    <nav aria-label={t('settings.groups')} class="sticky top-0 w-44 shrink-0 self-start">
      <label class="input mb-3 flex items-center gap-1.5 px-2">
        <Search size={14} class="text-fg-muted shrink-0" aria-hidden="true" />
        <input
          type="search"
          class="w-full min-w-0 bg-transparent text-sm outline-none"
          placeholder={t('settings.search')}
          aria-label={t('settings.search')}
          bind:value={query}
        />
      </label>
      <ul class="flex flex-col gap-0.5 text-sm">
        {#each CATEGORIES as c (c.id)}
          {const count = $derived(problemCount(c.groups.flatMap((g) => g.fields)))}
          <li>
            <button
              type="button"
              class="hit-above-0.5 hover:text-fg hover:bg-hover flex w-full justify-between rounded px-2 py-1 text-left {c.id ===
                category && !needle
                ? 'bg-surface-2 text-fg font-medium'
                : 'text-fg-muted'}"
              aria-current={c.id === category && !needle ? 'page' : undefined}
              onclick={() => choose(c.id)}
            >
              {t(`settings.category.${c.id}`)}
              {#if count}
                <span
                  class="text-danger tabular-nums"
                  aria-label={t('settings.problems', { n: count })}
                >
                  {count}
                </span>
              {/if}
            </button>
          </li>
        {/each}
      </ul>
    </nav>

    <div class="flex min-w-0 flex-1 flex-col gap-8">
      {#if loose.length}
        <ul class="text-danger text-sm">
          {#each loose as p (p.path)}
            <li>{p.path}: {p.message}</li>
          {/each}
        </ul>
      {/if}
      {#if needle}
        {#each found as hit (hit.group.id)}
          <section aria-labelledby="group-{hit.group.id}">
            <h2
              id="group-{hit.group.id}"
              class="border-line text-fg border-b pb-2 text-base font-medium"
            >
              {t(`settings.group.${hit.group.id}`)}
            </h2>
            <div class="divide-line divide-y">
              {#each hit.fields as f (f.path)}
                {@render field(f)}
              {/each}
            </div>
          </section>
        {:else}
          <p role="status" class="text-fg-muted text-sm">
            {t('settings.search.none', { query: query.trim() })}
          </p>
        {/each}
      {/if}
      {#each pageGroups as group (group.id)}
        {const basic = $derived(group.fields.filter((f) => !f.advanced && visible(f)))}
        {const expert = $derived(group.fields.filter((f) => f.advanced && visible(f)))}
        <section aria-labelledby="group-{group.id}">
          <div class="border-line flex items-center justify-between border-b pb-2">
            <h2 id="group-{group.id}" tabindex="-1" class="text-fg text-base font-medium">
              {t(`settings.group.${group.id}`)}
            </h2>
            {#if group.fields.length}
              <button
                type="button"
                class="text-fg-muted hover:text-fg text-xs underline-offset-2 hover:underline"
                onclick={() => resetGroup(group)}
              >
                {t('settings.reset', { group: t(`settings.group.${group.id}`) })}
              </button>
            {/if}
          </div>
          <p class="text-fg-muted mt-2 text-sm">{t(`settings.group.${group.id}.help`)}</p>
          {#if group.id === 'tiktok'}
            <TikTokCard />
          {/if}
          {#if group.id === 'youtube'}
            <YouTubeCard />
          {/if}
          {#if group.id === 'claude'}
            <LearnedCard />
          {/if}
          {#if group.id === 'channel'}
            <PreviewsCard />
          {/if}
          {#if group.id === 'subtitles'}
            <div class="mt-4 flex items-start gap-6">
              <div class="relative shrink-0">
                <SubtitlePreview
                  {subtitles}
                  splitHeight={Number(value('pipeline.split_cam_height') ?? 620)}
                  family={previewFonts.css(subtitleFont)}
                  sample={t('settings.preview.sample')}
                  label={t('settings.preview.label')}
                  offLabel={t('settings.preview.off')}
                  background={frame}
                  bind:y={
                    () => Number(subtitles['y'] ?? 1150), (v) => set('pipeline.subtitles.y', v)
                  }
                  moveLabel={t('settings.preview.height')}
                />
                {#if platform}<SafeZone {platform} />{/if}
              </div>
              <div class="text-fg-muted flex max-w-xs flex-col gap-2 text-xs">
                <p>{t('settings.preview.hint')}</p>
                {@render platformSelect()}
                {#if frameSources.length > 0}
                  <PreviewClipPicker
                    clips={frameSources}
                    value={previewChoice}
                    onchange={(v) => set('app.preview_clip', v)}
                  />
                  <p>{t('settings.preview_clip.hint')}</p>
                {/if}
                {#if !subtitleFont}
                  <p class="text-danger">
                    {t('settings.preview.no_font', { font: String(subtitles['font'] ?? '') })}
                  </p>
                {/if}
              </div>
            </div>
          {/if}
          {#if group.id === 'overlay' && logo['enabled'] !== false}
            <div class="mt-4 flex items-start gap-6">
              <div class="relative shrink-0">
                <LogoPreview
                  src={nameLogo ? nameLogo.src : logoSrc}
                  info={nameLogo ? nameLogo.info : logoInfo}
                  settings={{
                    x: logo['x'] as number | undefined,
                    y: logo['y'] as number | undefined,
                    width: logo['width'] as number | undefined,
                  }}
                  splitHeight={Number(value('pipeline.split_cam_height') ?? 620)}
                  background={frame}
                  label={t('settings.logo_preview.label')}
                  moveLabel={t('settings.logo_preview.move')}
                  sizeLabel={t('settings.logo_preview.size')}
                  onchange={placeLogo}
                />
                {#if platform}<SafeZone {platform} width={270} />{/if}
              </div>
              <div class="text-fg-muted flex max-w-xs min-w-0 flex-col gap-2 text-xs">
                <p>
                  {t(
                    nameLogo || (logo['source'] !== 'name' && logoSrc)
                      ? 'settings.logo_preview.hint'
                      : logo['source'] === 'name'
                        ? 'settings.logo_preview.no_name'
                        : 'settings.logo_preview.none',
                  )}
                </p>
                {#if logo['x'] != null}
                  <button type="button" class="btn-secondary self-start" onclick={logoToSeam}>
                    {t('settings.logo_preview.to_seam')}
                  </button>
                {/if}
                {@render platformSelect()}
                {#if frameSources.length > 0}
                  <PreviewClipPicker
                    clips={frameSources}
                    value={previewChoice}
                    onchange={(v) => set('app.preview_clip', v)}
                  />
                  <p>{t('settings.preview_clip.hint')}</p>
                {/if}
              </div>
            </div>
          {/if}
          {#if group.id === 'title'}
            <div class="mt-4 flex items-start gap-6">
              <div class="relative shrink-0">
                <HookPreview
                  title={titleOverlay}
                  splitHeight={Number(value('pipeline.split_cam_height') ?? 620)}
                  family={previewFonts.css(hookFont)}
                  text={t('settings.hook_preview.sample')}
                  label={t('settings.hook_preview.label')}
                  offLabel={t('settings.hook_preview.off')}
                  background={frame}
                />
                {#if platform}<SafeZone {platform} />{/if}
              </div>
              <div class="text-fg-muted flex max-w-xs flex-col gap-2 text-xs">
                <p>{t('settings.hook_preview.hint')}</p>
                {@render platformSelect()}
                {#if frameSources.length > 0}
                  <PreviewClipPicker
                    clips={frameSources}
                    value={previewChoice}
                    onchange={(v) => set('app.preview_clip', v)}
                  />
                  <p>{t('settings.preview_clip.hint')}</p>
                {/if}
                <p>
                  {hookFont
                    ? t(
                        titleOverlay['font']
                          ? 'settings.hook_preview.font_chosen'
                          : 'settings.hook_preview.font',
                        { font: hookFont.family },
                      )
                    : t('settings.hook_preview.no_font')}
                </p>
              </div>
            </div>
          {/if}
          <div class="divide-line divide-y">
            {#each basic as f (f.path)}
              {@render field(f)}
            {/each}
          </div>
          {#if expert.length}
            <details
              class="border-line mt-2 rounded border px-3"
              open={advancedOpen[group.id] || problemCount(expert) > 0}
              data-now={problemCount(expert) > 0 || undefined}
              ontoggle={(e) => (advancedOpen[group.id] = e.currentTarget.open)}
            >
              <summary class="text-fg-muted hover:text-fg cursor-pointer py-2 text-sm">
                {t('settings.advanced', { n: expert.length })}
              </summary>
              <div class="divide-line divide-y">
                {#each expert as f (f.path)}
                  {@render field(f)}
                {/each}
              </div>
            </details>
          {/if}
        </section>
      {/each}
    </div>
  </div>

  {#if confirmLegacy}
    <div
      role="alertdialog"
      aria-labelledby="legacy-title"
      class="border-warning mt-6 rounded-lg border px-4 py-3"
    >
      <p id="legacy-title" class="text-fg text-sm font-semibold">{t('settings.legacy.title')}</p>
      <p class="text-fg-muted mt-1 text-sm">{t('settings.legacy.body')}</p>
      <div class="mt-3 flex gap-3">
        <button type="button" class="btn-primary" onclick={() => save(true)}>
          {t('settings.legacy.confirm')}
        </button>
        <button type="button" class="btn-secondary" onclick={() => (confirmLegacy = false)}>
          {t('settings.legacy.cancel')}
        </button>
      </div>
    </div>
  {/if}

  <div
    class="bg-surface border-line sticky -bottom-8 -mx-8 -mb-8 flex items-center justify-end gap-3 border-t px-8 py-3"
  >
    <p role="status" class="text-fg-muted mr-auto text-sm">
      {#if localCount || problems.length}
        <span class="text-danger">
          {t('settings.problems', { n: localCount + problems.length })}
        </span>
      {:else if dirty}
        {t('settings.unsaved')}
      {/if}
    </p>
    <button type="button" class="btn-secondary" disabled={!dirty || saving} onclick={discard}>
      {t('settings.discard')}
    </button>
    <button
      type="button"
      class="btn-primary"
      disabled={!dirty || saving || localCount > 0}
      onclick={() => save()}
    >
      {t('settings.save')}
    </button>
  </div>
{/if}
