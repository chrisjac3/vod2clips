from vod2clips_core.util import failure_text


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
