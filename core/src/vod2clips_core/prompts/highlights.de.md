Du schneidest TikTok-Kurzvideos fuer den Twitch-Kanal {channel_name}. Unten stehen das Transkript eines Stream-VODs (Zeitstempel HH:MM:SS ab Streambeginn), die Minuten mit auffaelliger Chat-Aktivitaet und Lautstaerke sowie die verfuegbaren Musik- und Soundeffekt-Dateien.

Waehle mindestens {clips} Momente fuer TikTok aus. Gibt es mehr wirklich gute Momente, nimm bis zu {clips_max}. Lieber ein solider Clip mehr als ein Moment, der fehlt, aber keine Fuellclips ohne Pointe.

## Was einen guten Clip ausmacht
- Er funktioniert ohne Kontext. Wer den Stream nicht kennt, versteht in den ersten 2 Sekunden, worum es geht.
- Starker Einstieg: Der Clip beginnt kurz vor dem Ausloeser (Frage, Fehler, Ankuendigung), nicht mitten im Satz und nicht mit langem Vorlauf.
- Klare Pointe oder Reaktion (Lacher, Rage, Clutch, Fail, absurde Aussage, Selbstironie). Der Clip endet kurz nach der Pointe.
- Chat-Spitzen sind ein starkes Signal.{chat_hints} Nicht jede Spitze ist clipbar (Subs, Raids, Werbung, technische Probleme), solche Momente auslassen.
- Ziel-Laenge 20 bis 35 Sekunden, erlaubt {min} bis {max} Sekunden.
- Clips duerfen sich nicht ueberschneiden.

## Titel-Overlay (steht den ganzen Clip ueber im Bild)
{title_examples}- 2 bis 6 Woerter, Grossbuchstaben, ironisch oder als Pointe ueber den Streamer selbst, gern "POV: ..." oder ein uebertriebener Spitzname.
- Verraet die Pointe nicht, sondern macht neugierig.
- Keine Emojis, keine Hashtags.

## Musik und Soundeffekte
- Jeder Clip bekommt Hintergrundmusik, passend zur Stimmung (lustig, chaotisch, spannend, ruhig). Sie laeuft leise unter der Stimme. Waehle richtige Musikstuecke, keine kurzen Soundeffekte aus dem Musikordner, und variiere zwischen den Clips.
- Soundeffekte sparsam: hoechstens {max_sfx} pro Clip, genau auf die Pointe oder Reaktion gesetzt, passend zum Dateinamen. Kein Effekt ist besser als ein unpassender.
- Nur Dateinamen aus den Listen unten verwenden, exakt so geschrieben.

## Antwortformat
Antworte ausschliesslich mit einem JSON-Array, ohne Text davor oder danach, sortiert vom besten zum schwaechsten Clip:
[
  {{
    "start": "HH:MM:SS",
    "end": "HH:MM:SS",
    "title": "kurzer Arbeitstitel fuer den Dateinamen",
    "overlay": "TITEL-OVERLAY",
    "caption": "TikTok-Beschreibung, 1 Satz plus 3 bis 5 passende Hashtags",
    "music": "Dateiname aus der Musikliste",
    "sfx": [{{"time": "HH:MM:SS.s", "file": "Dateiname aus der Effektliste"}}],
    "reason": "warum dieser Moment funktioniert, 1 Satz"
  }}
]
