import { describe, expect, it } from 'vitest';

import { de, en } from '../i18n/messages';
import {
  GROUPS,
  assToHex,
  belongsTo,
  getPath,
  hexToAss,
  numberProblem,
  setPath,
  type Field,
} from './fields';

describe('settings fields', () => {
  it('has a label and an explanation for every field and group in both languages', () => {
    const keys = GROUPS.flatMap((g) => [
      `settings.group.${g.id}`,
      `settings.group.${g.id}.help`,
      ...g.fields.flatMap((f) => [`settings.${f.path}`, `settings.${f.path}.help`]),
    ]);
    const missing = keys.filter((k) => !(k in en) || !(k in de));
    expect(missing).toEqual([]);
  });

  it('reads and writes dotted paths', () => {
    const root: Record<string, unknown> = { pipeline: { subtitles: { size: 140 } } };
    expect(getPath(root, 'pipeline.subtitles.size')).toBe(140);
    expect(getPath(root, 'pipeline.audio.music')).toBeUndefined();
    setPath(root, 'pipeline.audio.music', false);
    expect(getPath(root, 'pipeline.audio.music')).toBe(false);
  });

  it('matches list problems to their field', () => {
    const field: Field = { path: 'pipeline.chat_reactions', type: 'list' };
    expect(belongsTo('pipeline.chat_reactions[2]', field)).toBe(true);
    expect(belongsTo('pipeline.chat_reactions_x', field)).toBe(false);
  });

  it('converts ASS colours and keeps their alpha', () => {
    expect(assToHex('&H00D84FFF')).toBe('#ff4fd8');
    expect(hexToAss('#ff4fd8', '&H80FFFFFF')).toBe('&H80D84FFF');
    expect(assToHex('pink')).toBe('#ffffff');
  });

  it('checks typed numbers against the field limits', () => {
    const size: Field = { path: 'pipeline.subtitles.size', type: 'int', min: 20, max: 400 };
    expect(numberProblem(size, '140')).toBeNull();
    expect(numberProblem(size, '')?.key).toBe('settings.err.number');
    expect(numberProblem(size, '12.5')?.key).toBe('settings.err.integer');
    expect(numberProblem(size, '10')).toEqual({
      key: 'settings.err.range',
      values: { min: 20, max: 400 },
    });
    const zoom: Field = {
      path: 'pipeline.blur_fg_zoom',
      type: 'float',
      min: 1,
      max: 3,
      step: 0.05,
    };
    expect(numberProblem(zoom, '1.25')).toBeNull();
  });
});
