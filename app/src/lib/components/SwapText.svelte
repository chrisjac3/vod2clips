<script lang="ts">
  // A short text or number that changes (#528): the old one blurs out while the new one blurs in,
  // or with `digits` only the digits that changed pop in. At rest this is plain text, and what
  // moves is a copy hidden from screen readers. Nothing moves on the first render.
  import { popDigits, still, swapText } from '../motion';

  let { text, digits = false }: { text: string; digits?: boolean } = $props();

  let box = $state<HTMLElement>();
  let before: { text: string; width: number } | null = null;

  $effect.pre(() => {
    const shown = box?.firstElementChild?.textContent;
    before =
      box && shown && shown !== text && !still() ? { text: shown, width: box.offsetWidth } : null;
  });
  $effect(() => {
    const now = text; // read first, or the effect would not follow it
    if (!box || !before || before.text === now) return;
    (digits ? popDigits : swapText)(box, before);
    before = null;
  });
</script>

<span bind:this={box} class="swap-text"><span>{text}</span></span>
