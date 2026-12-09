"""Command line entry point: ``python -m vod2clips_core``."""

import argparse
import sys

from . import __version__


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="vod2clips-core", description="VOD2Clips pipeline core")
    parser.add_argument("--version", action="version", version=f"%(prog)s {__version__}")
    sub = parser.add_subparsers(dest="command")
    sub.add_parser("run", help="process VODs (see `run --help`)", add_help=False)
    return parser


def main(argv: list[str] | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    args, rest = build_parser().parse_known_args(argv)
    if args.command == "run":
        from .main import main as run_main  # heavy imports only when running the pipeline

        return run_main(rest)
    build_parser().print_help()
    return 0


if __name__ == "__main__":
    sys.exit(main())
