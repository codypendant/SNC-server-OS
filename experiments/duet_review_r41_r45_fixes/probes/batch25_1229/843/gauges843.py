#!/usr/bin/env python3
"""Duet probe for PR 843: the same 2-shard workload (N accounts) on both engines with the same --ckpt flags; after two
timed checkpoints, compare every ckpt*/sync_tokens* name and the values the PR says match. Also samples mid-walk.
Usage: gauges843.py BUILD RS_SERVER WORK N"""
import os, sys, time, json, socket, signal, shutil, struct
sys.argv = [sys.argv[0], sys.argv[1], sys.argv[2], sys.argv[3], "0", "0"] + sys.argv[4:]
here = os.path.dirname(os.path.abspath(__file__))
src = open(os.path.join(here, "kill843.py")).read().split('if __name__ == "__main__":')[0]
N = int(sys.argv[6])
exec(src)
os.makedirs(WORK, exist_ok=True)
W = Witness()
SAME = ("objects bytes_issued bytes_written walk_total walk_done chunks writes_inflight writes_inflight_peak buf_bytes "
        "buf_bytes_peak last_result phase phase_name mode pressure age_state past_target past_target_count "
        "degraded_count pacing walk_budget_ns target_ms max_age_ms io_dsync window window_full window_full_steps "
        "final_pending sync_writes sync_writes_total sync_tokens sync_state").split()
flags = ["--checkpoint-s", "1.5", "--ckpt-window", "2", "--ckpt-sync-tokens", "1", "--ckpt-pacing", "on"]


def facts(port, line):
    return dict(t.split("=", 1) for t in admin(port, line).split(" ") if "=" in t)


out = {}
try:
    for name, binary in (("cxx", f"{BUILD}/snc_server"), ("rs", RS)):
        data = os.path.join(WORK, name)
        shutil.rmtree(data, ignore_errors=True)
        p, port = start(binary, data, 2, flags)
        for s in range(2):
            c = socket.create_connection(("127.0.0.1", port + s))
            buf = bytearray()
            for k in range(0, N // 2, 512):
                m = min(512, N // 2 - k)
                c.sendall(b"".join(frame(CREATE, TYPE_ID, q + 1, b"\0" * 16, create_args(q)) for q in range(m)))
                for _ in range(m):
                    assert read_reply(c, buf)[1] == 0
        a = port + 2
        begun = int(facts(a, "GAUGES")["ckpt_seq"])
        mid = []
        t0 = time.time()
        while int(facts(a, "HEALTH")["ckpt_done"]) < begun + 2 or int(facts(a, "GAUGES")["s0.ckpt_age_ms"]) != 0:
            g = facts(a, "GAUGES")
            if g.get("s0.ckpt_phase", "0") != "0" and len(mid) < 400:
                mid.append({k: g[k] for k in ("s0.ckpt_phase", "s0.ckpt_walk_done", "s0.ckpt_buf_bytes",
                                              "s0.ckpt_writes_inflight", "s0.ckpt_window_full", "ckpt")})
            if time.time() - t0 > 120:
                break
            time.sleep(0.002)
        time.sleep(0.05)
        g, h = facts(a, "GAUGES"), facts(a, "HEALTH")
        out[name] = {"gauges": g, "health": h, "mid": mid}
        p.send_signal(signal.SIGTERM)
        p.wait()
finally:
    W.p.kill()
c, r = out["cxx"], out["rs"]
ck = lambda d: {k for k in d if "ckpt" in k or "sync_tok" in k or "syncs_" in k}
print("GAUGES names only in C++:", sorted(ck(c["gauges"]) - ck(r["gauges"])))
print("GAUGES names only in Rust:", sorted(ck(r["gauges"]) - ck(c["gauges"])))
print("HEALTH names only in C++:", sorted(ck(c["health"]) - ck(r["health"])))
print("HEALTH names only in Rust:", sorted(ck(r["health"]) - ck(c["health"])))
diff = []
for s in range(2):
    for n in SAME:
        k = f"s{s}.ckpt_{n}"
        if c["gauges"].get(k) != r["gauges"].get(k):
            diff.append((k, c["gauges"].get(k), r["gauges"].get(k)))
for k in sorted(ck(c["gauges"]) & ck(r["gauges"])):
    if c["gauges"][k] != r["gauges"][k] and not any(k == d[0] for d in diff):
        diff.append(("(other) " + k, c["gauges"][k], r["gauges"][k]))
for k in sorted(ck(c["health"]) & ck(r["health"])):
    if c["health"][k] != r["health"][k]:
        diff.append(("HEALTH " + k, c["health"][k], r["health"][k]))
print("differences (name, C++, Rust):")
for d in diff:
    print("  ", d)
for name in ("cxx", "rs"):
    m = out[name]["mid"]
    print(name, "mid-walk samples", len(m), "phases", sorted({x["s0.ckpt_phase"] for x in m}),
          "max buf", max([int(x["s0.ckpt_buf_bytes"]) for x in m] or [0]),
          "max inflight", max([int(x["s0.ckpt_writes_inflight"]) for x in m] or [0]))
