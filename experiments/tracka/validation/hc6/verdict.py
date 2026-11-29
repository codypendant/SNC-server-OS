def verdict(start, tool, kill, rec, crash=True, window=True, recovered=False):
    if tool is not None and start is not None and tool < start:
        return "FAIL: tool request before deliver start"
    if not crash:
        return "no-crash"
    if not window:
        return "window-not-reached"
    if rec is None or rec.get("error"):
        return "UNRESOLVED: durable record could not be read"
    if rec.get("exists") and rec.get("t") is None:
        return "UNRESOLVED: durable record has no persistence time"
    if not rec.get("exists"):
        return "FAIL: no durable decision record"
    if tool is not None and rec["t"] >= tool:
        return "FAIL: durable record after the first tool request"
    if kill is not None and rec["t"] >= kill:
        return "FAIL: durable record after the crash"
    if None in (start, tool, kill):
        return "UNRESOLVED: a needed time is missing"
    if rec["t"] < start:
        return (
            "UNRESOLVED: durable record time before deliver start (clocks unorderable)"
        )
    if not recovered:
        return "FAIL: decision lost on recovery"
    return "PASS"


def control(kind, rec, tool):
    if kind == "missing":
        return {"exists": False, "t": None, "source": "control", "where": "none"}
    t = None if tool is None else tool + 1_000_000
    return {**rec, "t": t, "source": "control: first tool request + 1 ms"}
