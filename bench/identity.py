#!/usr/bin/env python3
"""Executable and configuration identity of a Track B baseline, checked
against bench/results/dc1-trackb/pins.json. The same command runs on the
GitHub VMs and the R640, so their outputs can be compared line by line.
Package versions and upstream binaries must equal the pins; locally built
binaries and harness files are recorded by hash.

With --config ID (a tuning.json entry) it also checks the effective
configuration in this process's environment, the one the run gets: Restate's
`restate-server --dump-config`, or PostgreSQL's $PG_SETTINGS (which pg.py
applies and checks with SHOW once the server is up). A value that differs
from the entry, or cannot be read, is a mismatch.

Usage: identity.py postgres PGBIN [--config ID] | identity.py restate RESTATE_DIR [--config ID]
       identity.py compare A.json B.json   (two saved outputs, key by key)
Prints one JSON object; exit 1 on any mismatch. compare exits 1 if any field
other than the HOST ones differs or is missing on either side, or if either
output lacks the effective configuration.
"""
import hashlib
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PINS = json.load(open(os.path.join(ROOT, "bench", "results", "dc1-trackb", "pins.json")))
TUNING = json.load(open(os.path.join(ROOT, "bench", "results", "dc1-trackb", "tuning.json")))
# Built or checked out per host. The PR head and main differ in commit; the harness files are compared by hash.
HOST = {"commit", "c++", "resp_bench sha256", "snc-restate sha256"}


def run(*argv, cwd=None, env=None):
    return subprocess.run(argv, capture_output=True, text=True, cwd=cwd, env=env).stdout.strip()


def sha(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def files(*paths):
    return {p: sha(os.path.join(ROOT, p)) for p in paths}


kind, where = sys.argv[1], sys.argv[2]
if kind == "compare":
    a, b = json.load(open(where)), json.load(open(sys.argv[3]))
    bad = 0
    for k in sorted(a.keys() | b.keys() | {"config", "config effective"}):
        same = k in a and k in b and a[k] == b[k]
        bad += not same and k not in HOST
        print(f"{'same' if same else 'host' if k in HOST else 'DIFF'}  {k}: {a.get(k)} | {b.get(k)}")
    sys.exit(1 if bad else 0)
config = sys.argv[sys.argv.index("--config") + 1] if "--config" in sys.argv else None
git = ["git", "-c", "safe.directory=*", "-C", ROOT]
status = subprocess.run([*git, "status", "--porcelain"], capture_output=True, text=True)
got = {"commit": run(*git, "rev-parse", "HEAD"), "dirty": bool(status.stdout.strip()) if status.returncode == 0 else "unknown",
       "c++": run("c++", "--version").splitlines()[0]}
if os.path.exists(os.path.join(ROOT, "build", "resp_bench")):
    got["resp_bench sha256"] = sha(os.path.join(ROOT, "build", "resp_bench"))
got.update(files("bench/identity.py", "bench/resp_bench.cpp", "bench/results/dc1-trackb/tuning.json",
                 "bench/durability/dlw.py", "bench/durability/snc.py"))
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
    homes = [os.path.expanduser("~"), os.path.expanduser("~" + os.environ.get("SUDO_USER", ""))]
    home = next((h for h in homes if os.path.exists(f"{h}/.cargo/bin/rustc")), None)
    try:
        got["rustc"] = run(f"{home}/.cargo/bin/rustc" if home else "rustc", "--version", cwd=where,
                           env=dict(os.environ, RUSTUP_HOME=f"{home}/.rustup") if home else None).split()[1]
    except (OSError, IndexError):
        got["rustc"] = "unknown"
    got.update(files("bench/durability/restate.py", "bench/restate/src/main.rs", "bench/restate/Cargo.lock"))
diff = {k: [got[k], v] for k, v in PINS.items() if k in got and got[k] != v}
if config:
    entry = [c for cs in TUNING.values() for c in cs if c["id"] == config]
    want = entry[0]["settings"] if entry else None
    if kind == "restate":
        eff = dict(re.findall(r'^(default-num-partitions|rocksdb-total-memory-size) = "?([^"\n]*)"?$', conf, re.M))
        wal = re.findall(r"^rocksdb-disable-wal(?:-fsync)? = (\S+)$", conf, re.M)
        eff["rocksdb-disable-wal*"] = "all false" if wal and set(wal) == {"false"} else str(wal)
        exp = None if want is None else {k: str(v) for k, v in want.items()}
        if exp:
            exp["rocksdb-total-memory-size"] = re.sub(r"^(\d+)GiB$", r"\1.0 GiB", exp["rocksdb-total-memory-size"])
            exp["rocksdb-disable-wal*"] = "all false"
    else:
        try:
            eff = {k.lower(): str(v) for k, v in json.loads(os.environ.get("PG_SETTINGS", "null")).items()}
        except (AttributeError, ValueError):
            eff = None
        exp = None if want is None else {k: str(v) for k, v in want.items()}
    got["config"] = config
    got["config effective"] = eff
    if exp is None or eff != exp:
        diff["config effective"] = [eff, exp]
print(json.dumps(got, indent=1))
if diff:
    print(f"differs from pins.json (got, pinned): {json.dumps(diff)}", file=sys.stderr)
sys.exit(1 if diff else 0)
