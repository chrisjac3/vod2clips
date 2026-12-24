"""Command line entry point: ``python -m vod2clips_core``."""

import argparse
import sys
from pathlib import Path

from . import __version__


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="vod2clips-core", description="VOD2Clips pipeline core")
    parser.add_argument("--version", action="version", version=f"%(prog)s {__version__}")
    sub = parser.add_subparsers(dest="command")
    sub.add_parser("run", help="process VODs (see `run --help`)", add_help=False)
    lst = sub.add_parser("list", help="past broadcasts of a channel as JSON (newest first)")
    lst.add_argument("--channel", required=True)
    lst.add_argument("--limit", type=int, default=50)
    clips = sub.add_parser("clips", help="Twitch clips of a channel as JSON (most viewed first)")
    clips.add_argument("--channel", required=True)
    clips.add_argument("--days", type=int, default=7, help="period: 1, 7, 30 or more (all time)")
    clips.add_argument("--limit", type=int, default=50)
    ref = sub.add_parser("reference", help="style profile of a short video as JSON (#167)")
    ref.add_argument("--config", required=True, type=Path)
    ref.add_argument("--video", required=True, type=Path)
    ref.add_argument("--sheet", type=Path, help="write small pictures of the video to this JPEG")
    still = sub.add_parser("still", help="one frame of a clip as rendered, as PNG (#316); request on stdin")
    still.add_argument("--config", required=True, type=Path)
    still.add_argument("--video", required=True, type=Path)
    still.add_argument("--out", required=True, type=Path)
    model = sub.add_parser("fetch-model", help="download the Whisper model of the settings (#333)")
    model.add_argument("--config", required=True, type=Path)
    return parser


def main(argv: list[str] | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    args, rest = build_parser().parse_known_args(argv)
    if args.command == "run":
        from .main import main as run_main  # heavy imports only when running the pipeline

        return run_main(rest)
    if args.command == "list":
        import json

        from .twitch import list_vod_details

        try:
            vods = list_vod_details(args.channel, args.limit)
        except Exception as e:  # noqa: BLE001
            print(f"could not list the VODs of '{args.channel}': {str(e)[-500:]}", file=sys.stderr)
            return 2
        # ASCII escapes: the console code page (cp1252) cannot print emoji in titles.
        print(json.dumps(vods))
        return 0
    if args.command == "clips":
        import json

        from .twitch import list_clips

        try:
            clips = list_clips(args.channel, args.days, args.limit)
        except Exception as e:  # noqa: BLE001
            print(f"could not list the clips of '{args.channel}': {str(e)[-500:]}", file=sys.stderr)
            return 2
        print(json.dumps(clips))
        return 0
    if args.command == "reference":
        import json

        from .references import profile
        from .util import load_config

        try:
            result = profile(args.video, load_config(args.config), args.sheet)
        except Exception as e:  # noqa: BLE001
            print(f"could not analyse the video: {str(e)[-500:]}", file=sys.stderr)
            return 2
        print(json.dumps(result))
        return 0
    if args.command == "still":
        import json

        from .still import make
        from .util import load_config

        try:
            request = json.loads(sys.stdin.buffer.read())
            make(args.video, request, args.out, load_config(args.config))
        except Exception as e:  # noqa: BLE001
            print(f"could not render the frame: {str(e)[-500:]}", file=sys.stderr)
            return 2
        return 0
    if args.command == "fetch-model":
        from . import models
        from .util import load_config

        try:
            models.fetch(load_config(args.config))
        except Exception as e:  # noqa: BLE001
            print(f"could not download the speech model: {str(e)[-500:]}", file=sys.stderr)
            return 2
        return 0
    build_parser().print_help()
    return 0


if __name__ == "__main__":
    sys.exit(main())
