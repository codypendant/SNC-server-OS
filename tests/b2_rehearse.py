#!/usr/bin/env python3
"""B2 recovery rehearsal at small scale, on a disposable host (CI VM or cloud container, never the R640):
bench/b2_recover.py on SYSTEM with its selected configuration (b2.env_for), once as B2 runs it and once with a
60 s bound and a settled check that never succeeds. Checks: the system's processes were killed 120 to 140 s into the load, it restarted, served
and settled, every account acknowledged before the kill is there and money is conserved (the judge), the bound is
enforced, and nothing the rehearsal started is left running. Run from the repository root:
  b2_rehearse.py SYSTEM   (snc, restate or outbox; with the system built as in .github/workflows/durability.yml)
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, "bench")
import b2  # noqa: E402
import witness_state  # noqa: E402

NAMES = {"snc": ["snc_server"], "restate": ["restate-server", "snc-restate"], "outbox": ["postgres", "psql"]}
RATE = {"snc": 1000, "restate": 200, "outbox": 500}


def running(system):
    p = subprocess.run(["pgrep", "-x", "|".join(NAMES[system])], capture_output=True, text=True)
    return set(p.stdout.split())


def rehearse(system, bound=None):
    """As bench/b2.py runs a recovery: aim with no creation time, and if the kill lands outside 120 to 140 s, rerun
    aimed with the observed error (b2.kill_create_s). The runner allows one retry; the rehearsal allows two, since its
purpose is the kill, restart and judge, and every timing miss is printed (owner decision D3)."""
    tries = [attempt(system, bound, 0.0)]
    while len(tries) < 3 and tries[-1][0] == 2 and tries[-1][1].get("loaded_s"):
        aim = b2.kill_create_s([dict(tries[-1][1], kind="recover", verdict="invalid")])
        print(f"retry aimed with creation {aim:.1f} s", flush=True)
        tries.append(attempt(system, bound, aim))
    return tries[-1][2]


def attempt(system, bound, aim):
    d = tempfile.mkdtemp(prefix=f"snc-b2-rehearse-{system}-")
    os.makedirs(f"{d}/mnt")
    before = running(system)
    env = dict(b2.env_for(system), B2_TEST="1", B2_OBJECTS="3000", B2_CLIENT_CPUS="0,1", DLW_MNT=f"{d}/mnt")
    if bound is not None:
        env.update(B2_SETTLE_S=str(bound), B2_SETTLE_NEVER="1")
    auth = witness_state.Authority("build", d, witness_state.outside_server_ports()) if system == "snc" else None
    if auth:
        env["SNC_SERVER_ARGS"] = " ".join(auth.args)
    try:
        p = subprocess.run([sys.executable, "bench/b2_recover.py", system, d, str(RATE[system]), str(aim)], env=env,
                           capture_output=True, text=True, timeout=1800)
    finally:
        if auth:
            auth.stop()
    lines = [json.loads(x) for x in p.stdout.splitlines() if x.startswith("{")]
    rec = next((x for x in lines if "recovery" in x), {})
    mark = next((x for x in lines if "mark_ns" in x), {})
    left = sorted(running(system) - before)
    print(json.dumps({"system": system, "bound": bound, "rc": p.returncode, **rec,
                      **{k: mark.get(k) for k in ("must", "in_doubt", "bad")}, "left running": left}), flush=True)
    if bound is None:
        ok = (p.returncode == 0 and rec.get("recovery") == "settled" and b2.LOADED[0] <= rec.get("loaded_s", 0) <= b2.LOADED[1]
              and set(NAMES[system]) <= set(rec.get("killed", []))
              and mark.get("bad") == 0 and mark.get("must", 0) > 0 and rec.get("settle_s", -1) >= rec.get("serve_s", 0))
    else:
        ok = p.returncode == 1 and rec.get("recovery") == f"did not settle within {bound} s"
    ok = ok and not left
    if not ok:
        print(p.stdout[-3000:], p.stderr[-3000:], sep="\n")
        if os.path.exists(f"{d}/server.log"):
            print(open(f"{d}/server.log").read()[-3000:])
    shutil.rmtree(d, ignore_errors=True)
    return p.returncode, rec, ok


def main():
    system = sys.argv[1]
    ok = rehearse(system)
    ok &= rehearse(system, bound=60)
    print("REHEARSAL", system, "PASS" if ok else "FAIL")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
