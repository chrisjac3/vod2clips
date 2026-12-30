import { describe, expect, it } from 'vitest';

import { RunSteps, planFor } from './steps';

const states = (r: RunSteps) => r.steps.map((s) => `${s.stage}:${s.state}`);

describe('run steps (#171)', () => {
  it('plans a VOD, a select-only run and a Twitch clip', () => {
    expect(planFor('123', false)).toHaveLength(7);
    expect(planFor('123', true).at(-1)).toBe('select');
    expect(planFor('clip:Slug', false)).not.toContain('select');
    expect(planFor('file:abc', false)).toEqual(['audio', 'transcribe', 'render']);
    expect(planFor('file:abc', false, true)).toContain('select');
  });

  it('plans an AI edit of a rendered clip without the steps of a whole run (#554)', () => {
    expect(planFor('123', false, true)).toEqual(['download', 'audio', 'render', 'cleanup']);
    expect(planFor('clip:Slug', false, true)).toEqual([
      'download',
      'audio',
      'transcribe',
      'render',
    ]);
    const r = new RunSteps('123', false, true);
    r.apply('download', 'end');
    r.apply('audio', 'skip');
    r.apply('transcribe', 'skip');
    r.apply('select', 'skip');
    r.apply('render', 'start');
    expect(states(r)).toEqual(['download:done', 'audio:skipped', 'render:current', 'cleanup:todo']);
  });

  it('keeps finished steps as done and counts the current one', () => {
    const r = new RunSteps('123', false);
    expect(r.position).toBe(1);
    r.apply('download', 'start');
    r.apply('download', 'end');
    r.apply('audio', 'start');
    expect(states(r).slice(0, 3)).toEqual(['download:done', 'audio:current', 'transcribe:todo']);
    expect(r.position).toBe(2);
  });

  it('marks reported and silent skips, and ignores stages outside the plan', () => {
    const r = new RunSteps('123', false);
    r.apply('list', 'start');
    r.apply('download', 'start');
    r.apply('audio', 'skip');
    r.apply('facecam', 'skip');
    r.apply('render', 'start'); // transcript and selection were stored, no events
    r.apply('render', 'end');
    r.apply('cleanup', 'start'); // no Resolve export
    expect(states(r)).toEqual([
      'download:done',
      'audio:skipped',
      'transcribe:skipped',
      'select:skipped',
      'render:done',
      'resolve:skipped',
      'cleanup:current',
    ]);
    expect(r.position).toBe(7);
  });
});
