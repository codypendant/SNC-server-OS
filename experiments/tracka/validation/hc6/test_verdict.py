from verdict import control, verdict

REC = {"exists": True, "t": 50}


def v(start=0, tool=100, kill=110, rec=REC, crash=True, window=True, ok=True):
    return verdict(start, tool, kill, rec, crash, window, ok)


def test_pass():
    assert v() == "PASS"


def test_tool_before_start():
    assert v(start=200).startswith("FAIL: tool request before deliver start")


def test_no_crash_and_window():
    assert v(crash=False) == "no-crash"
    assert v(window=False) == "window-not-reached"
    assert v(tool=None, rec=None, window=False) == "window-not-reached"


def test_unreadable_record():
    assert v(rec=None).startswith("UNRESOLVED")
    assert v(rec={"error": "boom"}).startswith("UNRESOLVED")


def test_record_without_time():
    assert v(rec={"exists": True, "t": None}).startswith("UNRESOLVED")


def test_no_record_beats_recovery():
    assert v(rec={"exists": False, "t": None}) == "FAIL: no durable decision record"


def test_record_after_tool():
    for t in (100, 101):
        r = v(rec={"exists": True, "t": t})
        assert r == "FAIL: durable record after the first tool request"


def test_record_after_kill():
    r = v(tool=None, rec={"exists": True, "t": 110})
    assert r == "FAIL: durable record after the crash"


def test_missing_times():
    for kw in ({"start": None}, {"tool": None}, {"kill": None}):
        assert v(**kw).startswith("UNRESOLVED: a needed time is missing")


def test_lost_on_recovery():
    assert v(ok=False) == "FAIL: decision lost on recovery"


def test_durability_before_recovery():
    assert v(rec={"exists": False}, ok=False).startswith("FAIL: no durable")
    assert v(rec={"exists": True, "t": 105}, ok=False).endswith("first tool request")


def test_controls():
    assert v(rec=control("missing", REC, 100)) == "FAIL: no durable decision record"
    late = control("late", REC, 100)
    assert late["t"] == 1_000_100
    assert v(rec=late) == "FAIL: durable record after the first tool request"
    assert control("late", REC, None)["t"] is None


def test_record_before_deliver_start_is_unorderable():
    assert v(rec={"exists": True, "t": -5}).startswith("UNRESOLVED")
