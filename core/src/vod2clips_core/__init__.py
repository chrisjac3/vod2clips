"""VOD2Clips pipeline core."""

from importlib.metadata import PackageNotFoundError, version

try:
    __version__ = version("vod2clips-core")
except PackageNotFoundError:  # running from a source tree without install
    __version__ = "0.0.0"
