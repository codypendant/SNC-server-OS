#!/usr/bin/env python3
"""The durability qualification of one tuning configuration
(bench/results/dc1-trackb/tuning.json): dlw.py run with 20 marks and its
negative controls, on the workload of the matching durability.yml step, with
the configuration's server settings and client connections, and the 8
client threads of the frozen load shape. First, identity.py --config checks
the pins and the effective configuration under the run's environment; a
mismatch fails the qualification. The last line, also saved as
qualification-ID.json, records the identity output with the result.

Usage (as root, from the repository root): qualify.py ID PGBIN
"""
import hashlib
import json
import os
import subprocess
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
    a = f"{os.getcwd()}/bench/restate {acks} 1000000000"
    # Diagnostics on disposable copies; the judge (restate.py check) and its image are unchanged.
    check = f"sh -c 'python3 bench/durability/restate_mark_diag.py {a}; exec python3 {s} check {a}'"
    # Restate on CPUs 0-1, the client on 2-3, as on the R640 (b2.py): unpinned, at 8 x 1,024 connections the
    # client's polling takes the server's CPUs and the load backs up to the depth limit (docs/handoff/RS_Qualify_Collapse.md).
    pin = os.environ.get("QUALIFY_PIN", "1") == "1"
    load = [*(["taskset", "-c", "0,1"] if pin else []), "python3", "bench/durability/restate_reconcile.py", "load",
            f"{os.getcwd()}/bench/restate", rb, acks, *(["--cpus", "2,3"] if pin else []),
            "--threads", "8", "--conns", str(c["conns"]),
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
kind, where = ("restate", "bench/restate") if base == "restate" else ("postgres", PGBIN)
ident = subprocess.run(["python3", "bench/identity.py", kind, where, "--config", ID], env=env, capture_output=True,
                       text=True)
print(ident.stdout + ident.stderr, flush=True)


def record(result, rc):
    """The qualification record, also saved as qualification-ID.json (uploaded by qualify.yml)."""
    line = json.dumps({"qualification": ID, "result": result, "dlw_rc": rc, "identity": ident.stdout,
                       "identity stderr": ident.stderr,
                       "identity sha256": hashlib.sha256(ident.stdout.encode()).hexdigest()})
    open(f"qualification-{ID}.json", "w").write(line + "\n")
    print(line)


if ident.returncode:
    record("IDENTITY MISMATCH", None)
    sys.exit(f"{ID}: identity or effective configuration mismatch, not qualified")
rc = subprocess.run(["python3", "bench/durability/dlw.py", "run", "--work", work, "--build-replay-log", *dlw,
                     "--check", check, "--", *load], env=env).returncode
record("ok" if rc == 0 else "FAILED", rc)
sys.exit(rc)
