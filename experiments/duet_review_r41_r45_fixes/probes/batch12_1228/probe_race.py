"""Duet probe for PR 793: force a late NOT READY in x7b (stall node 4 ~1 s
just before node 3's SIGSTOP) and simulate a witness missing replies right
after the read that shows it (next reads: None, then the older READY state).
usage: probe_race.py TESTS_DIR BUILD_DIR LOGFILE [noinject]"""
import os, signal, subprocess, sys, time, json
TESTS, BUILD, LOG = sys.argv[1:4]
INJECT = "noinject" not in sys.argv[4:]
sys.argv = [sys.argv[0], BUILD]
sys.path.insert(0, TESTS)
import test_xnode_proc as tx
fc = tx.fc
log = open(LOG, "w")
def note(*a):
    log.write(f"{time.time():.3f} " + " ".join(map(str, a)) + "\n"); log.flush()

S = {"c": None, "stops": 0, "frozen": False, "ready": None, "injected": False, "queue": []}
orig_init = tx.XCluster.__init__
def init(self, *a, **k):
    orig_init(self, *a, **k); S["c"] = self
tx.XCluster.__init__ = init

orig_sig = subprocess.Popen.send_signal
def send_signal(self, sig):
    c = S["c"]
    if c is not None and self is c.server[3] and sig == signal.SIGSTOP:
        S["stops"] += 1
        if S["stops"] == 1:
            note("stall node 4 for 1.0 s before stopping node 3")
            orig_sig(c.server[4], signal.SIGSTOP); time.sleep(1.0); orig_sig(c.server[4], signal.SIGCONT)
        note(f"SIGSTOP node 3 (stop #{S['stops']}); role4={c.role(4)}")
        orig_sig(self, sig); S["frozen"] = True
        return
    if c is not None and self is c.server[3] and sig == signal.SIGCONT:
        note("SIGCONT node 3"); S["frozen"] = False
    return orig_sig(self, sig)
subprocess.Popen.send_signal = send_signal

real = fc.ha_state
def ha_state(c, g):
    if g == 1 and S["queue"]:
        v = S["queue"].pop(0)
        note(f"ha_state INJECTED {v} (role4={c.role(4)})")
        return v
    st = real(c, g)
    if g == 1 and st and st[2] is False and not S["frozen"]:
        S["ready"] = st
    r = S["ready"]
    if (g == 1 and S["frozen"] and st and r and st[2] is True and st[0] > r[0]
            and st[1] == r[1] and st[3] == r[3]):
        note(f"ha_state late NOT READY read {st} after READY {r}; role4={c.role(4)}")
        if INJECT and not S["injected"]:
            S["injected"] = True
            S["queue"] = [None, r]
            note(f"arming injection: next reads -> None, {r}")
    return st
fc.ha_state = ha_state

t = time.time()
work = __import__("tempfile").mkdtemp(prefix="duet793-", dir="/tmp/duet793/work")
try:
    res = tx.SCEN["x7b"](work)
except Exception as e:
    res = {"pass": False, "error": repr(e)[:600]}
res["s"] = round(time.time() - t, 1)
res.pop("xnode", None); res.pop("load", None)
note("RESULT", json.dumps(res))
print(json.dumps(res))
