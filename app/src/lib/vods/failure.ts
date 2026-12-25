// Why a VOD or Twitch clip failed, from the raw text of the core (#401).
import { t } from '../i18n/index.svelte';

/** Common causes in the texts of ffmpeg, Python, Windows and TwitchDownloaderCLI; first match wins. */
const CAUSES = [
  [
    /no space left|errno 28\b|winerror 112\b|not enough (disk )?space|disk full/i,
    'vods.failure.disk',
  ],
  [/deleted\/expired VOD/i, 'vods.failure.gone'],
  [/insufficient access to VOD/i, 'vods.failure.access'],
  [
    /getaddrinfo|winerror 100(54|60|61)\b|\([\w.-]*(twitch\.tv|ttvnw\.net|cloudfront\.net):443\)/i,
    'vods.failure.network',
  ],
  [
    /not found \(neither configured|^(ffmpeg|ffprobe|TwitchDownloaderCLI) not found/i,
    'vods.failure.tool',
  ],
] as const;

/** One line for the user: a known cause in their language, else the text without the core's code. */
export function failureText(raw: string): string {
  const text = raw.replace(/^(vod|clip)_failed: /, '');
  const cause = CAUSES.find(([pattern]) => pattern.test(text));
  return cause ? t(cause[1]) : text;
}
