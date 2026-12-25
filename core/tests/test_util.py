import pytest

from vod2clips_core.util import failure_text, finished_video


def test_the_end_of_a_long_output_is_kept():
    """#401: ffmpeg says at the end what went wrong."""
    noise = "\n".join(f"[mp4 @ 0000] warning {i}" for i in range(200))
    text = failure_text(RuntimeError(f"Command failed (1): ffmpeg\n{noise}\nNo space left on device"))
    assert text.startswith("Command failed (1): ffmpeg\n…")
    assert text.endswith("No space left on device")
    assert len(text) == 500


def test_a_stack_trace_is_left_out():
    error = RuntimeError(
        "TwitchDownloaderCLI failed (1):\n"
        "System.NullReferenceException: Invalid VOD, deleted/expired VOD possibly?\n"
        "at TwitchDownloaderCore.VideoDownloader.DownloadAsync()\n   bei Program.Main()"
    )
    assert failure_text(error).endswith("deleted/expired VOD possibly?")


def test_an_error_without_a_text_names_its_type():
    assert failure_text(KeyError()) == "KeyError()"


def test_a_video_appears_only_when_it_is_complete(tmp_path):
    out = tmp_path / "01_clip.mp4"
    out.write_bytes(b"old")
    with pytest.raises(KeyboardInterrupt), finished_video(out) as part:
        part.write_bytes(b"half")
        raise KeyboardInterrupt
    assert [(f.name, f.read_bytes()) for f in tmp_path.iterdir()] == [("01_clip.mp4", b"old")]
    with finished_video(out) as part:
        part.write_bytes(b"new")
    assert [(f.name, f.read_bytes()) for f in tmp_path.iterdir()] == [("01_clip.mp4", b"new")]
