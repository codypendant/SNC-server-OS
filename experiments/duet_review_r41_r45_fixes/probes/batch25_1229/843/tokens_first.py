#!/usr/bin/env python3
"""Duet probe for PR 843: token counters right after a new space's start, and after a restart, on both engines."""
import os, sys, time, signal, shutil
sys.argv = [sys.argv[0], sys.argv[1], sys.argv[2], sys.argv[3], "0", "0"]
src = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "kill843.py")).read().split('if __name__ == "__main__":')[0]
exec(src)
os.makedirs(WORK, exist_ok=True)
W = Witness()
keys = ["sync_tokens_requests", "sync_tokens_grants", "s0.ckpt_token_acquired", "s0.ckpt_token_ticket", "s0.ckpt_completed", "ckpt", "ckpt_seq"]
try:
    for name, binary in (("cxx", f"{BUILD}/snc_server"), ("rs", RS)):
        data = os.path.join(WORK, name)
        shutil.rmtree(data, ignore_errors=True)
        for run in ("new", "restart"):
            p, port = start(binary, data, 2, ["--ckpt-sync-tokens", "1"])
            time.sleep(0.3)
            g = dict(t.split("=", 1) for t in admin(port + 2, "GAUGES").split() if "=" in t)
            print(name, run, {k: g.get(k) for k in keys})
            p.send_signal(signal.SIGTERM); p.wait()
finally:
    W.p.kill()
