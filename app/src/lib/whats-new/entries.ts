// "What's new?" texts shown after an update (#285), one entry per version, newest first. Written
// for users like the release notes: what they notice, no issue numbers. The release skill adds the
// entry for each new version.

export type Entry = { version: string; de: string[]; en: string[] };

export const ENTRIES: Entry[] = [
  {
    version: '0.1.0-beta.7',
    de: [
      'Neuer Clip-Editor: großer Monitor und eine Zeitleiste über die ganze Breite. Du siehst Schnitte, Layout, Hook, Untertitel, Musik und Effekte sofort, ohne zu rendern.',
      'Im Editor teilst du Clips, wählst das Layout pro Abschnitt, schneidest über den Text und verschiebst Untertitel, Hook, Musik und Effekte. Rückgängig und Tastenkürzel gibt es auch.',
      'Wenn das Schneiden von Pausen eingeschaltet ist, zeigt der Editor die Pausen als Vorschläge, die du einzeln annimmst oder ablehnst.',
      'Auf Knopfdruck schneidet die KI einen Clip selbst und legt ihn als zusätzliche Version ab.',
      'Bessere Vorschläge: Die Auswahl berücksichtigt Twitch-Clips deiner Zuschauer, den Streamtitel, die gespielten Spiele und deine bisherigen Entscheidungen in der Prüfung.',
      'Schnelleres Rendern: Clips laufen je nach Rechner parallel, und auch Grafikchips von Intel und AMD werden genutzt.',
      'In der Galerie mehrere Clips markieren und zusammen rendern, senden oder löschen. Aufrufe und Likes deiner TikTok-Clips lassen sich anzeigen.',
      'Der Editor und die Vorschauen in den Einstellungen zeigen, was TikTok, Shorts und Reels überdecken.',
      'Schlägt etwas fehl, steht der Grund jetzt verständlich dabei. Für Fehlerberichte erstellst du unter Logs ein Diagnosepaket.',
      'Die tägliche Prüfung läuft auch im Akkubetrieb und holt verpasste Läufe nach. Dazu kommen viele weitere Fehlerbehebungen.',
    ],
    en: [
      'New clip editor: a large monitor and a timeline across the full width. You see cuts, layout, hook, subtitles, music and effects right away, without rendering.',
      'In the editor you split clips, choose the layout per segment, cut by the text, and move subtitles, hook, music and effects. There is undo and there are keyboard shortcuts.',
      'With pause cutting switched on, the editor shows the pauses as suggestions that you accept or reject one by one.',
      'At the press of a button, the AI edits a clip by itself and saves it as an extra version.',
      "Better suggestions: the selection takes into account your viewers' Twitch clips, the stream title, the games played and your earlier decisions in the review.",
      'Faster rendering: clips render in parallel where the computer allows it, and Intel and AMD graphics are used too.',
      'Mark several clips in the gallery and render, send or delete them together. Views and likes of your TikTok clips can be shown.',
      'The editor and the previews in the settings show what TikTok, Shorts and Reels cover.',
      'When something fails, the reason is now shown in plain words. For bug reports, create a diagnostics package under Logs.',
      'The daily check also runs on battery and catches up on missed runs. Many more fixes are included.',
    ],
  },
  {
    version: '0.1.0-beta.6',
    de: [
      'Clips als Entwurf an TikTok senden: Du richtest einmal deine eigene TikTok-App in den Einstellungen ein, danach landet ein Clip mit einem Klick in deinem TikTok-Postfach.',
      'Eigenes Logo in jeder Größe, frei platziert und skaliert auf einer 9:16-Vorschau, nur im Split-Layout oder überall. Alternativ wird dein Kanalname in drei Stilen zum Logo.',
      'Im Clip-Editor: Abschnitte auf einer Zeitleiste herausschneiden, die Musiklautstärke pro Clip ändern sowie Hook und Untertitel nach oben oder unten schieben.',
      'Von Hand gesetzte Clips dürfen länger sein als die Maximallänge.',
      'In der Prüfung läuft jeder Clip als Videovorschau.',
      'Die Einstellungen zeigen eine Kategorie nach der anderen, lassen sich durchsuchen und einzelne Werte zurücksetzen. Die Standardhöhe der Untertitel ziehst du direkt in der Vorschau.',
      'Ordner im Assets-Tab lassen sich einklappen.',
      'Stille Pausen werden zuverlässig herausgeschnitten, ohne dabei Wörter abzuschneiden.',
      '„In DaVinci Resolve öffnen“ findet den Clip auch, nachdem du den Ausgabeordner geändert hast.',
    ],
    en: [
      'Send clips to TikTok as drafts: set up your own TikTok app once in the settings, then a clip lands in your TikTok inbox with one click.',
      'Your own logo in any size, placed and resized freely on a 9:16 preview, in the split layout only or everywhere. Or turn your channel name into a logo in three styles.',
      'In the clip editor: cut parts out on a timeline, change the music volume per clip, and move the hook and subtitles up or down.',
      'Clips set by hand may be longer than the maximum length.',
      'Review shows each clip as a video preview.',
      'Settings show one category at a time, can be searched, and single values can be reset. Drag the default subtitle height right in the preview.',
      'Folders in the Assets tab can be collapsed.',
      'Silent pauses are cut out reliably, without cutting off words.',
      '"Open in DaVinci Resolve" finds the clip even after you changed the output folder.',
    ],
  },
];
