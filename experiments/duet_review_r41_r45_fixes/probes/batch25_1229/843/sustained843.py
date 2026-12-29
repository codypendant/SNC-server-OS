#!/usr/bin/env python3
"""Duet probe for PR 843: a big walk (N accounts, 1 shard) under steady client load with short target/max age, on both
engines: does the checkpoint end, how long, and what do age state and catch-up say. Usage: BUILD RS WORK N"""
import os, sys, time, signal, shutil, socket, random
N = int(sys.argv[4])
sys.argv = [sys.argv[0], sys.argv[1], sys.argv[2], sys.argv[3], "0", "0"]
src = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "kill843.py")).read().split('if __name__ == "__main__":')[0]
exec(src)
os.makedirs(WORK, exist_ok=True)
W = Witness()
flags = ["--checkpoint-s", "1", "--ckpt-target-ms", "300", "--ckpt-max-age-ms", "600", "--ckpt-window", "1",
         "--ckpt-walk-min-us", "1", "--ckpt-walk-max-us", "1", "--ckpt-walk-ceiling-us", "250"]
facts = lambda port, line: dict(t.split("=", 1) for t in admin(port, line).split() if "=" in t)
try:
    for name, binary in (("cxx", f"{BUILD}/snc_server"), ("rs", RS)):
        data = os.path.join(WORK, name)
        shutil.rmtree(data, ignore_errors=True)
        p, port = start(binary, data, 1, flags)
        c = socket.create_connection(("127.0.0.1", port)); buf = bytearray(); ids = {}
        for k in range(0, N, 512):
            m = min(512, N - k)
            c.sendall(b"".join(frame(CREATE, TYPE_ID, q + 1, b"\0" * 16, create_args(0)) for q in range(m)))
            for _ in range(m):
                q, st, app, tid = read_reply(c, buf); ids[tid] = 0
        ws = [Worker(port, random.Random(i), list(ids.items())[i::3], 64) for i in range(3)]
        for w in ws: w.start()
        t0 = time.time(); seen = set(); ages = []
        d0 = int(facts(port + 1, "HEALTH")["ckpt_done"])
        while time.time() - t0 < 12:
            h = facts(port + 1, "HEALTH")
            seen.add((h["ckpt_state"], h["ckpt_past_target"], h["ckpt_catchup"]))
            ages.append(int(h["ckpt_age_ms"]))
            time.sleep(0.02)
        h, g = facts(port + 1, "HEALTH"), facts(port + 1, "GAUGES")
        for w in ws: w.stop = True
        for w in ws: w.join(5)
        print(name, "ops", sum(w.ops for w in ws), "ckpts done in 12 s", int(h["ckpt_done"]) - d0, "max age ms", max(ages),
              "last_ms", h["ckpt_last_ms"], "states(state,past_target,catchup)", sorted(seen),
              "degraded_count", g.get("s0.ckpt_degraded_count"), "past_target_count", g.get("s0.ckpt_past_target_count"),
              "catchup_steps", g.get("s0.ckpt_catchup_steps"), "walk_steps", g.get("s0.ckpt_walk_steps"), flush=True)
        p.send_signal(signal.SIGTERM); p.wait()
finally:
    W.p.kill()
