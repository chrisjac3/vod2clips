from vod2clips_core import platform


def test_lock_is_exclusive_until_released(tmp_path):
    lock = tmp_path / "vod" / "run.lock"
    first = platform.try_lock(lock)
    assert first is not None
    assert platform.try_lock(lock) is None
    first.close()
    again = platform.try_lock(lock)
    assert again is not None
    again.close()
