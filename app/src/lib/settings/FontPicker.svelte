<script lang="ts">
  // A font family from the assets ("Your fonts") or the fonts installed on the computer (#162),
  // with a search, since there can be hundreds. Keyboard: arrows, Enter, Escape.
  import { t } from '../i18n/index.svelte';

  let {
    id,
    value,
    mine,
    installed,
    autoLabel = null,
    describedBy = undefined,
    invalid = false,
    onchange,
  }: {
    id: string;
    value: string;
    /** Families of the fonts in the assets. */
    mine: string[];
    /** Families of the installed fonts. */
    installed: string[];
    /** Label of the empty value, if it is allowed (e.g. "Automatic"). */
    autoLabel?: string | null;
    describedBy?: string;
    invalid?: boolean;
    onchange: (family: string) => void;
  } = $props();

  let open = $state(false);
  let query = $state('');
  let active = $state(0);

  const norm = (s: string) => s.toLocaleLowerCase();
  const has = (list: string[], f: string) => list.some((x) => norm(x) === norm(f));
  const matches = (f: string) => norm(f).includes(norm(query.trim()));
  // The current value stays selectable even when its font is gone
  const mineAll = $derived(
    value && !has(mine, value) && !has(installed, value) ? [...mine, value] : mine,
  );
  const mineShown = $derived(mineAll.filter(matches));
  const installedShown = $derived(installed.filter((f) => matches(f) && !has(mineAll, f)));
  const withAuto = $derived(autoLabel != null && !query.trim());
  const options = $derived([...(withAuto ? [''] : []), ...mineShown, ...installedShown]);
  const optionId = (i: number) => `${id}-option-${i}`;
  const shown = (family: string) => (family === '' ? (autoLabel ?? '') : family);

  function openList() {
    open = true;
    query = '';
    active = Math.max(
      0,
      options.findIndex((o) => norm(o) === norm(value)),
    );
  }

  function choose(family: string | undefined) {
    if (family === undefined) return;
    onchange(family);
    open = false;
  }

  function move(by: number) {
    if (!open) openList();
    if (options.length === 0) return;
    active = (active + by + options.length) % options.length;
    document.getElementById(optionId(active))?.scrollIntoView?.({ block: 'nearest' });
  }

  function key(e: KeyboardEvent) {
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      move(e.key === 'ArrowDown' ? 1 : -1);
    } else if (e.key === 'Enter' && open) {
      e.preventDefault();
      choose(options[active]);
    } else if (e.key === 'Escape' && open) {
      e.preventDefault();
      open = false;
    }
  }
</script>

{#snippet option(family: string)}
  {const i = $derived(options.indexOf(family))}
  <div
    id={optionId(i)}
    role="option"
    aria-selected={norm(family) === norm(value)}
    class={[
      'cursor-pointer truncate rounded px-2 py-1 text-sm',
      { 'bg-line': i === active, 'text-accent-text': norm(family) === norm(value) },
    ]}
    tabindex="-1"
    onmousedown={(e) => e.preventDefault()}
    onclick={() => choose(family)}
    onkeydown={() => {}}
    onmouseenter={() => (active = i)}
  >
    {shown(family)}
  </div>
{/snippet}

<div class="relative w-64">
  <input
    {id}
    class="input w-full"
    role="combobox"
    autocomplete="off"
    aria-expanded={open}
    aria-controls="{id}-list"
    aria-autocomplete="list"
    aria-activedescendant={open && options.length ? optionId(active) : undefined}
    aria-invalid={invalid ? true : undefined}
    aria-describedby={describedBy}
    placeholder={t('settings.fonts.search')}
    value={open ? query : shown(value)}
    onfocus={openList}
    onclick={() => open || openList()}
    oninput={(e) => {
      query = e.currentTarget.value;
      open = true;
      active = 0;
    }}
    onkeydown={key}
    onblur={() => (open = false)}
  />
  {#if open}
    <div
      id="{id}-list"
      role="listbox"
      class="bg-surface-2 border-line absolute z-20 mt-1 max-h-72 w-full overflow-auto rounded-md border p-1 shadow-lg"
    >
      {#if withAuto}
        {@render option('')}
      {/if}
      {#if mineShown.length}
        <div role="group" aria-labelledby="{id}-mine">
          <div id="{id}-mine" class="text-fg-muted px-2 pt-2 pb-1 text-xs">
            {t('settings.fonts.mine')}
          </div>
          {#each mineShown as family (family)}
            {@render option(family)}
          {/each}
        </div>
      {/if}
      {#if installedShown.length}
        <div role="group" aria-labelledby="{id}-installed">
          <div id="{id}-installed" class="text-fg-muted px-2 pt-2 pb-1 text-xs">
            {t('settings.fonts.installed')}
          </div>
          {#each installedShown as family (family)}
            {@render option(family)}
          {/each}
        </div>
      {/if}
      {#if options.length === 0}
        <p class="text-fg-muted px-2 py-1 text-sm">{t('settings.fonts.none')}</p>
      {/if}
    </div>
  {/if}
</div>
