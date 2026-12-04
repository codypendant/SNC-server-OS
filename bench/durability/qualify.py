#!/usr/bin/env python3
"""The durability qualification of one tuning configuration
(bench/results/dc1-trackb/tuning.json): dlw.py run with 20 marks and its
negative controls, on the workload of the matching durability.yml step, with
the configuration's server settings and client connections, and the 8
client threads of the frozen load shape.

Usage (as root, from the repository root): qualify.py ID PGBIN
"""
import json
import os
import sys

ID, PGBIN = sys.argv[1], sys.argv[2]
configs = json.load(open("bench/results/dc1-trackb/tuning.json"))
(base, c), = [(b, c) for b, cs in configs.items() for c in cs if c["id"] == ID]
work, rb = f"/var/tmp/dlw-{ID}", f"{os.getcwd()}/build/resp_bench"
acks, env = f"{work}/acks", dict(os.environ)
probe = ["--start-balance", "1000000000", "--verify", "--probe-pct", "5"]
if base == "restate":
    for k, v in c["settings"].items():
        env["RESTATE_" + k.upper().replace("-", "_")] = str(v)
    s = "bench/durability/restate.py"
    # Creating the accounts over 2 x 8 x 1,024 connections takes ~25 s; marks
    # start after it. At 1,024 connections per thread a call takes 1-6 s on
    # these VMs, so the control gap is 5 s, or no call falls between the two
    # marks (void). The window covers the 20 marks that follow.
    dlw = ["--size-mb", "2048", "--interval", "1", "--tight-ms", "5000", "--delay", "30"]
    check = f"python3 {s} check {os.getcwd()}/bench/restate {acks} 1000000000"
    load = ["python3", s, "load", f"{os.getcwd()}/bench/restate", rb, acks, "--threads", "8", "--conns", str(c["conns"]),
            "--depth", "256", "--objects", "3000", "--rate", "1000", "--seconds", "160", "--warmup", "2",
            "--transfer", "50", "--reads", "20", *probe, "--probe-slo-us", "500000"]
else:
    env["PG_SETTINGS"] = json.dumps(c["settings"])
    s = "bench/durability/pg.py"
    dlw = ["--size-mb", "1024"]
    check = f"python3 {s} check {PGBIN} {acks} 1000000000"
    mix = ["--transfer", "50", "--reads", "20"]
    if base == "postgres-outbox":
        env["PG_OUTBOX"] = f"{c['workers']},{c['batch']},{c['idle_ms']}"
        mix = ["--transfer", "100"]
    load = ["python3", s, "load", PGBIN, rb, acks, "--threads", "8", "--conns", str(c["conns"]), "--objects", "3000",
            "--rate", "2000", "--seconds", "16", "--warmup", "2", *mix, *probe, "--probe-slo-us", "100000"]
print(f"{ID} ({base}): {json.dumps(c)}", flush=True)
os.execvpe("python3", ["python3", "bench/durability/dlw.py", "run", "--work", work, "--build-replay-log", *dlw,
                       "--check", check, "--", *load], env)
