// "What's new?" texts shown after an update (#285), one entry per version, newest first. Written
// for users like the release notes: what they notice, no issue numbers. The release skill adds the
// entry for each new version.

export type Entry = { version: string; de: string[]; en: string[] };

export const ENTRIES: Entry[] = [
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
