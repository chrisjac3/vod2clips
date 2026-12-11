import { render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';

import SubtitlePreview from './SubtitlePreview.svelte';

const base = {
  font: 'Anton',
  size: 140,
  y: 1150,
  color: '&H00FFFFFF',
  highlight_color: '&H00D84FFF',
  outline: 7,
  uppercase: true,
  words_per_chunk: 2,
};

describe('subtitle preview', () => {
  it('shows a chunk of words with the second one highlighted', () => {
    render(SubtitlePreview, {
      subtitles: base,
      splitHeight: 620,
      family: 'subtitle-font-0',
      sample: 'Das war knapp',
      label: 'Subtitle preview',
      offLabel: 'Subtitles are off',
    });
    const box = screen.getByRole('img', { name: 'Subtitle preview' });
    expect(box).toHaveTextContent('DAS WAR');
    expect(box).not.toHaveTextContent('KNAPP');
    const words = box.querySelectorAll('span > span');
    expect((words[0] as HTMLElement).style.color).toBe('rgb(255, 255, 255)');
    expect((words[1] as HTMLElement).style.color).toBe('rgb(255, 79, 216)');
    const line = box.firstElementChild as HTMLElement;
    expect(line.style.fontFamily).toContain('subtitle-font-0');
    // y 1150 of 1920 in a 216 × 384 box
    expect(line.style.top).toBe(`${1150 * 0.2}px`);
  });

  it('follows case, word count and transparency', () => {
    render(SubtitlePreview, {
      subtitles: { ...base, uppercase: false, words_per_chunk: 3, color: '&H80FFFFFF' },
      splitHeight: 620,
      family: null,
      sample: 'Das war knapp',
      label: 'Subtitle preview',
      offLabel: 'Subtitles are off',
    });
    const box = screen.getByRole('img', { name: 'Subtitle preview' });
    expect(box).toHaveTextContent('Das war knapp');
    const first = box.querySelector('span > span') as HTMLElement;
    expect(Number(first.style.opacity)).toBeCloseTo(1 - 0x80 / 255);
    expect((box.firstElementChild as HTMLElement).style.fontFamily).not.toContain('subtitle-font');
  });

  const eight = 'That was so close, we barely made it';

  it('shows up to 8 words and wraps them within the frame like libass (#164)', () => {
    render(SubtitlePreview, {
      subtitles: { ...base, words_per_chunk: 8 },
      splitHeight: 620,
      family: null,
      sample: eight,
      label: 'Subtitle preview',
      offLabel: 'Subtitles are off',
    });
    const box = screen.getByRole('img', { name: 'Subtitle preview' });
    expect(box).toHaveTextContent('THAT WAS SO CLOSE, WE BARELY MADE IT');
    const line = box.firstElementChild as HTMLElement;
    // 1080 px minus the 60 px margins on each side, at the preview's scale of 0.2
    expect(line.style.maxWidth).toBe(`${960 * 0.2}px`);
    expect(line.className).toContain('text-wrap:balance');
  });

  it('says when subtitles are off instead of showing words (#164)', () => {
    render(SubtitlePreview, {
      subtitles: { ...base, enabled: false },
      splitHeight: 620,
      family: null,
      sample: eight,
      label: 'Subtitle preview',
      offLabel: 'Subtitles are off',
    });
    const box = screen.getByRole('img', { name: 'Subtitle preview: Subtitles are off' });
    expect(box).toHaveTextContent('Subtitles are off');
    expect(box).not.toHaveTextContent('THAT');
  });
});
