# 0013 Optional AI edit of a clip: the AI writes a plan, the core renders it

- Status: Accepted
- Date: 2026-12-24

## Context
The maintainer wants a button that has the AI edit a finished clip completely (cuts, zooms, reactions in the full frame, effects), in the style of the user's reference clips. The normal render only cuts pauses and switches layouts.

The input holds words, chat and pictures from strangers, so the AI must not run tools or code (ADR 0010, #342). The timeline editor keeps segments in time order and has no zooms or effects (ADR 0012).

## Decision
- **On demand only.** A button per clip; never part of a normal run. `run --vod ID --clips 2 --ai-cut` or `run --twitch-clip SLUG --ai-cut`. One AI call per click.
- **An extra version.** The result goes to `ki_schnitt/<name>.mp4` next to `ohne_musik` and `mit_musik`. The other versions, `selection.json` and the editor's model stay as they are. The app finds the file by its path, so the protocol and the database do not change.
- **The AI only writes a plan** (`ai_cut.py`): a JSON list with one object of source ranges, view, zoom, speed, hold, effect, extra text, sound file and words to bleep. Each segment can move or hide the hook and the subtitles (#471), so they do not cover a face or important gameplay; the core keeps them apart and inside the frame. The core keeps known fields within fixed limits, moves cuts out of words and drops the rest.
- **What the AI sees:** one still per second (fewer in clips over a minute) with its time, the words with their times, loudness, chat, and the style references. Stills go only to Claude Code, through `--input-format stream-json`, with the same flags against tools as the selection. Codex and local models edit from the text.
- **Style references get pictures.** `reference --sheet` keeps up to 20 small stills of a reference in the data folder. References added before have none until they are added again.
- **Rendering** (`ai_cut_render.py`): every shot on its own, joined, then the usual last pass of `render.py` for hook, subtitles, logo, loudness, endcard, music and effects.

## Addition of 2026-12-28: a clip from the user's own video (#473)
`run --cut-file PATH --file-id ID` makes one clip from any video on the computer. Up to 2 minutes go to the AI as a whole. From a longer video a first call picks the best passage by transcript and loudness, and a second one edits it with pictures. Here the edit is the clip itself, so it goes to `ohne_musik` and `mit_musik`. An upright video fills the frame as it is.

The user can say what they want from the clip (`--ai-prompt TEXT`, #513): one prompt for all videos added together and one more for a single video, which counts more. Both go into the choice of the passage and into the edit. They are the user's own words, so they may steer the AI; the plan is checked like any other.

## Addition of 2026-12-28: changing a finished edit (#474)
The plan of a finished edit is kept as `ki_schnitt/<name>.json`, with the clip's times and words. It can be changed in two ways, and the result replaces the last edit:
- **By a wish** (`--ai-wish TEXT`): the AI gets the same input as before, its last plan and the wish, and writes the whole plan again. One call.
- **By hand** (`--ai-plan FILE`): the app shows the plan's segments; the edited plan goes through the same checks and is rendered without the AI.

A plan only fits the clip it was made for: once the clip's times changed, the core asks for a new edit. The plan stays apart from the timeline editor's model.

## Considered options
- The AI with tools, as an agent: more freedom, but strangers' text could steer it, and it costs many times more.
- Storing the plan in the timeline editor's model: it would need free order, zooms and effects there, which ADR 0012 leaves out.
- A second call in which the AI reviews its own render: doubles the cost; can be added later.

## Consequences
- Stills of the user's stream leave the computer for the AI provider when the button is used. The button says so.
- The plan cannot be changed by hand; the button can only be pressed again.
