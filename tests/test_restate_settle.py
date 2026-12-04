#!/usr/bin/env python3
"""A Restate credit retried while the service was down is delivered only after
its backoff (about 14 s here), so the mark check must wait for no pending
invocation, not for balances that stop moving (RS-04 m8 on PR #216)."""
import json
import os
import signal
import subprocess
import sys
import tempfile
import time
import urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "bench", "durability"))
d = tempfile.mkdtemp(prefix="snc-settle-")
os.makedirs(f"{d}/mnt")
os.environ["DLW_MNT"] = f"{d}/mnt"
import restate as r  # noqa: E402


def post(path, body):
    req = urllib.request.Request(f"http://127.0.0.1:{r.INGRESS}{path}", data=json.dumps(body).encode(),
                                 headers={"content-type": "application/json"})
    urllib.request.urlopen(req, timeout=30).close()


rd = os.path.join(ROOT, "bench", "restate")
procs = r.server(rd)
try:
    r.http(r.ADMIN, "/deployments", {"uri": f"http://127.0.0.1:{r.SVC}"})
    post("/Acct/a/create", 0)
    svc = procs.pop()
    os.killpg(svc.pid, signal.SIGTERM)
    svc.wait()
    post("/Acct/a/credit/send", 5)
    time.sleep(25)
    procs.append(r.start_service(rd))
    r.wait_serving()
    early = r.balances().get("a")
    n, waited = r.delivered()
    late = r.balances().get("a")
finally:
    r.stop(procs)
    subprocess.run(["rm", "-rf", d])
print(f"balance right after the service started {early}, after {waited} s with {n} pending {late}")
ok = n == 0 and late == 5
print("PASS" if ok else "FAIL")
sys.exit(0 if ok else 1)
