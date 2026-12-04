#!/usr/bin/env python3
"""bench/identity.py fails on a configuration mismatch (Codex review of #216).

compare: an invariant field that differs exits 1; a HOST field does not.
--config: a run whose effective configuration is not the tuning.json entry
(left at the default, a wrong value, an unknown ID, WAL fsync off) is a
mismatch; the matching configuration is not.

Usage: test_identity.py restate | test_identity.py postgres PGBIN
"""
import json
import os
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ID = os.path.join(ROOT, "bench", "identity.py")
fails = []


def check(name, ok):
    print(f"{'ok  ' if ok else 'FAIL'} {name}")
    if not ok:
        fails.append(name)


def compare(a, b):
    paths = []
    for x in (a, b):
        with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
            json.dump(x, f)
        paths.append(f.name)
    rc = subprocess.run(["python3", ID, "compare", *paths], capture_output=True).returncode
    for p in paths:
        os.remove(p)
    return rc


def config_mismatch(kind, where, cid, **env):
    base = {k: v for k, v in os.environ.items() if not k.startswith("RESTATE_") and k != "PG_SETTINGS"}
    r = subprocess.run(["python3", ID, kind, where, "--config", cid], capture_output=True, text=True,
                       env=dict(base, **env))
    return r.returncode != 0 and "config effective" in r.stderr, r


base = {"commit": "a", "restate config": ["x"], "resp_bench sha256": "1", "c++": "gcc", "config": "RS-01",
        "config effective": {"default-num-partitions": "24"}}
check("compare: identical exits 0", compare(base, base) == 0)
check("compare: host-built binary or commit differs exits 0",
      compare(base, dict(base, **{"resp_bench sha256": "2", "commit": "b"})) == 0)
check("compare: invariant field differs exits 1", compare(base, dict(base, **{"restate config": ["y"]})) == 1)
check("compare: invariant field missing exits 1",
      compare(base, {k: v for k, v in base.items() if k != "restate config"}) == 1)
check("compare: null and missing are not equal",
      compare(dict(base, x=None), base) == 1)
nocfg = {k: v for k, v in base.items() if not k.startswith("config")}
check("compare: outputs without the effective configuration exit 1", compare(nocfg, nocfg) == 1)

if sys.argv[1] == "restate":
    rd = os.path.join(ROOT, "bench", "restate")
    good = {"RESTATE_DEFAULT_NUM_PARTITIONS": "24", "RESTATE_ROCKSDB_TOTAL_MEMORY_SIZE": "8GiB"}
    check("RS-02 left at the default (2 GiB) fails", config_mismatch("restate", rd, "RS-02")[0])
    check("RS-02 with 8 partitions fails",
          config_mismatch("restate", rd, "RS-02", **dict(good, RESTATE_DEFAULT_NUM_PARTITIONS="8"))[0])
    check("RS-02 with WAL fsync disabled fails",
          config_mismatch("restate", rd, "RS-02", RESTATE_BIFROST__LOCAL__ROCKSDB_DISABLE_WAL_FSYNC="true", **good)[0])
    check("unknown configuration fails", config_mismatch("restate", rd, "RS-99", **good)[0])
    m, r = config_mismatch("restate", rd, "RS-02", **good)
    check("RS-02 as configured matches", not m and '"rocksdb-total-memory-size": "8.0 GiB"' in r.stdout)
else:
    pgbin = sys.argv[2]
    pg05 = json.dumps({"max_connections": "300", "shared_buffers": "8GB", "commit_delay": "50", "commit_siblings": "5"})
    check("PG-03 without PG_SETTINGS fails", config_mismatch("postgres", pgbin, "PG-03")[0])
    check("PG-03 with PG-01's settings fails",
          config_mismatch("postgres", pgbin, "PG-03", PG_SETTINGS=json.dumps({"max_connections": "300",
                                                                               "shared_buffers": "8GB"}))[0])
    check("PG-03 with unreadable PG_SETTINGS fails", config_mismatch("postgres", pgbin, "PG-03", PG_SETTINGS="{")[0])
    check("PG-03 with PG-04's extra wal_buffers fails",
          config_mismatch("postgres", pgbin, "PG-03", PG_SETTINGS=json.dumps(dict(json.loads(pg05),
                                                                                    wal_buffers="64MB")))[0])
    d = tempfile.mkdtemp(prefix="snc-pgshow-")
    os.makedirs(f"{d}/mnt")
    if os.geteuid() == 0:
        subprocess.run(["chown", "-R", "postgres:postgres", d])
    r = subprocess.run(["python3", "-c", "import sys; sys.path.insert(0, 'bench/durability'); import pg, sys; "
                        "p, _ = pg.server(sys.argv[1]); pg.stop(p)", pgbin], cwd=ROOT, capture_output=True, text=True,
                       env=dict(os.environ, DLW_MNT=f"{d}/mnt", PG_SETTINGS=json.dumps({"shared_buffers": "1024MB"})))
    subprocess.run(["pkill", "-f", f"{d}/mnt/pg"])
    subprocess.run(["rm", "-rf", d])
    check("pg.py: a server whose SHOW differs from PG_SETTINGS is refused",
          r.returncode != 0 and "effective settings" in r.stderr)
    check("PG-03 as configured matches", not config_mismatch("postgres", pgbin, "PG-03", PG_SETTINGS=pg05)[0])
print("FAIL " + ", ".join(fails) if fails else "PASS")
sys.exit(1 if fails else 0)
