#!/usr/bin/env python3
"""Executable and configuration identity of a Track B baseline, checked
against bench/results/dc1-trackb/pins.json. The same command runs on the
GitHub VMs and the R640, so their outputs can be compared line by line.
Package versions and upstream binaries must equal the pins; locally built
binaries and harness files are recorded by hash.

Usage: identity.py postgres PGBIN | identity.py restate RESTATE_DIR
       identity.py compare A.json B.json   (two saved outputs, key by key)
Prints one JSON object; exit 1 if anything differs from a pin.
"""
import hashlib
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PINS = json.load(open(os.path.join(ROOT, "bench", "results", "dc1-trackb", "pins.json")))


def run(*argv, cwd=None):
    return subprocess.run(argv, capture_output=True, text=True, cwd=cwd).stdout.strip()


def sha(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def files(*paths):
    return {p: sha(os.path.join(ROOT, p)) for p in paths}


kind, where = sys.argv[1], sys.argv[2]
if kind == "compare":
    a, b = json.load(open(where)), json.load(open(sys.argv[3]))
    for k in sorted(a.keys() | b.keys()):
        print(f"{'same' if a.get(k) == b.get(k) else 'DIFF'}  {k}: {a.get(k)} | {b.get(k)}")
    sys.exit(0)
got = {"commit": run("git", "-C", ROOT, "rev-parse", "HEAD"), "dirty": bool(run("git", "-C", ROOT, "status", "--porcelain")),
       "c++": run("c++", "--version").splitlines()[0]}
if os.path.exists(os.path.join(ROOT, "build", "resp_bench")):
    got["resp_bench sha256"] = sha(os.path.join(ROOT, "build", "resp_bench"))
got.update(files("bench/resp_bench.cpp", "bench/results/dc1-trackb/tuning.json"))
if kind == "postgres":
    for pkg in ("postgresql-18", "postgresql-client-18", "postgresql-18-jit", "libpq5", "libpq-dev"):
        got[pkg] = run("dpkg-query", "-W", "-f=${Version}", pkg)
    got["postgres --version"] = run(f"{where}/postgres", "--version")
    got["postgres sha256"] = sha(f"{where}/postgres")
    got.update(files("bench/durability/pg.py", "bench/postgres/schema.sql", "bench/postgres/outbox.sql"))
else:
    got["restate-server --version"] = run(f"{where}/bin/restate-server", "--version")
    got["restate-server sha256"] = sha(f"{where}/bin/restate-server")
    conf = run(f"{where}/bin/restate-server", "--dump-config")
    got["restate config"] = [ln for ln in conf.splitlines()
                             if re.match(r"(default-num-partitions|rocksdb-total-memory-size) =", ln) or "wal" in ln]
    got["snc-restate sha256"] = sha(f"{where}/target/release/snc-restate")
    lock = open(f"{where}/Cargo.lock").read()
    got["restate-sdk"] = re.search(r'name = "restate-sdk"\nversion = "([^"]+)"', lock).group(1)
    rustc = os.path.expanduser("~/.cargo/bin/rustc")
    got["rustc"] = run(rustc if os.path.exists(rustc) else "rustc", "--version", cwd=where).split()[1]
    got.update(files("bench/durability/restate.py", "bench/restate/src/main.rs", "bench/restate/Cargo.lock"))
diff = {k: [got[k], v] for k, v in PINS.items() if k in got and got[k] != v}
print(json.dumps(got, indent=1))
if diff:
    print(f"differs from pins.json (got, pinned): {json.dumps(diff)}", file=sys.stderr)
sys.exit(1 if diff else 0)
