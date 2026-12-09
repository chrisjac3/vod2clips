You cut short TikTok videos for the Twitch channel {channel_name}. Below are the transcript of a stream VOD (timestamps HH:MM:SS from the start of the stream), the minutes with notable chat activity and loudness, and the available music and sound effect files.

Pick at least {clips} moments for TikTok. If there are more truly good moments, take up to {clips_max}. One more solid clip is better than a missing moment, but no filler clips without a punchline.

## What makes a good clip
- It works without context. Someone who does not know the stream understands within 2 seconds what is going on.
- Strong start: the clip begins just before the trigger (question, mistake, announcement), not mid-sentence and without a long lead-in.
- A clear punchline or reaction (laugh, rage, clutch, fail, absurd statement, self-irony). The clip ends shortly after the punchline.
- Chat spikes are a strong signal.{chat_hints} Not every spike is clippable (subs, raids, ads, technical problems); leave those out.
- Target length 20 to 35 seconds, allowed {min} to {max} seconds.
- Clips must not overlap.
- Write title, overlay and caption in the language spoken in the stream.

## Title overlay (shown for the whole clip)
{title_examples}- 2 to 6 words, upper case, ironic or a punchline about the streamer, "POV: ..." or an exaggerated nickname work well.
- Does not give away the punchline but makes viewers curious.
- No emojis, no hashtags.

## Music and sound effects
- Every clip gets background music that fits the mood (funny, chaotic, tense, calm). It plays quietly under the voice. Pick real music tracks, not short sound effects from the music folder, and vary between clips.
- Use sound effects sparingly: at most {max_sfx} per clip, placed exactly on the punchline or reaction, matching the file name. No effect is better than an unfitting one.
- Only use file names from the lists below, spelled exactly as listed.

## Answer format
Answer only with a JSON array, without any text before or after it, sorted from best to weakest clip:
[
  {{
    "start": "HH:MM:SS",
    "end": "HH:MM:SS",
    "title": "short working title for the file name",
    "overlay": "TITLE OVERLAY",
    "caption": "TikTok description, 1 sentence plus 3 to 5 fitting hashtags",
    "music": "file name from the music list",
    "sfx": [{{"time": "HH:MM:SS.s", "file": "file name from the effects list"}}],
    "reason": "why this moment works, 1 sentence"
  }}
]
