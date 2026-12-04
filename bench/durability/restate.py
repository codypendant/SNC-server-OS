#!/usr/bin/env python3
"""Restate (bench/restate) under bench/durability/dlw.py run, with the same
mark check as snc.py.

  load   restate-server on $DLW_MNT/restate (WAL fsync on, the default), the
         Acct service registered, and resp_bench --restate with --ack-log ACKS
         and the given arguments
  check  restate-server alone on the replayed data, whose balances are read
         from its state table over SQL until stable (what probe reads saw
         must be there, snc.seen_bad); then the service, and once an
         ingress call goes through and no invocation is pending, the accounts
         in ACKS are read again

Ports are fixed, since the registered deployment URI is on the image.
Usage: restate.py load RESTATE_DIR RESP_BENCH ACKS RESP_BENCH_ARG...
       restate.py check RESTATE_DIR ACKS START_BALANCE
RESTATE_DIR holds bin/restate-server and target/release/snc-restate.
"""
from http.client import HTTPException
import json
import os
import signal
import socket
import struct
import subprocess
import sys
import time
import traceback
import urllib.error
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import snc  # noqa: E402

INGRESS, ADMIN, NODE, SVC = 18080, 19070, 15122, 19080


def http(port, path, body=None, timeout=10):
    """GET, or POST of body as JSON; the reply as JSON."""
    req = urllib.request.Request(f"http://127.0.0.1:{port}{path}",
                                 data=None if body is None else json.dumps(body).encode(),
                                 headers={"content-type": "application/json", "accept": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read() or b"null")


def server(rdir, service=True):
    """restate-server, and with service the Acct service, on $DLW_MNT."""
    if any(k.startswith("RESTATE_") and "DISABLE_WAL" in k for k in os.environ):
        sys.exit("RESTATE_*DISABLE_WAL* is forbidden (CRITERIA.md)")
    # A leftover server on these ports would be read instead of the image.
    for port in (INGRESS, ADMIN, NODE, SVC):
        try:
            socket.create_connection(("127.0.0.1", port), 0.5).close()
        except OSError:
            continue
        print(f"port {port} already in use", file=sys.stderr)
        sys.exit(2)
    log = open(os.path.join(os.path.dirname(os.environ["DLW_MNT"]), "server.log"), "a")
    env = dict(os.environ, RESTATE_BASE_DIR=os.path.join(os.environ["DLW_MNT"], "restate"), RESTATE_NODE_NAME="b2",
               RESTATE_LISTEN_MODE="tcp", RESTATE_INGRESS__BIND_ADDRESS=f"127.0.0.1:{INGRESS}",
               RESTATE_ADMIN__BIND_ADDRESS=f"127.0.0.1:{ADMIN}", RESTATE_BIND_ADDRESS=f"127.0.0.1:{NODE}",
               RESTATE_DISABLE_TELEMETRY="true")
    procs = [subprocess.Popen([f"{rdir}/bin/restate-server", "--no-logo"], env=env, stdout=log, stderr=log,
                              start_new_session=True)]
    if service:
        procs.append(start_service(rdir))
    deadline = time.time() + 120
    while time.time() < deadline and all(p.poll() is None for p in procs):
        try:
            http(ADMIN, "/health")
            urllib.request.urlopen(f"http://127.0.0.1:{INGRESS}/restate/health", timeout=2).close()
            return procs
        except OSError:
            time.sleep(0.2)
    stop(procs)
    print("restate did not start", file=sys.stderr)
    sys.exit(2)


def start_service(rdir):
    log = open(os.path.join(os.path.dirname(os.environ["DLW_MNT"]), "server.log"), "a")
    return subprocess.Popen([f"{rdir}/target/release/snc-restate", f"127.0.0.1:{SVC}"], stdout=log, stderr=log,
                            start_new_session=True)


def stop(procs):
    for p in procs:
        os.killpg(p.pid, signal.SIGTERM)
    for p in procs:
        try:
            p.wait(30)
        except subprocess.TimeoutExpired:
            os.killpg(p.pid, signal.SIGKILL)
            p.wait()


def key(x):
    """The ack log's 32 hex digits (hi, lo) as resp_bench's object key."""
    return struct.pack("<QQ", int(x[:16], 16), int(x[16:], 16)).hex()


def query(sql):
    """Rows of a query over every partition. While one is still starting, the
    query answers 5xx, or its streamed reply is cut off (never valid JSON), so retry."""
    deadline = time.time() + 120
    while True:
        try:
            return http(ADMIN, "/query", {"query": sql}, timeout=60)["rows"]
        except urllib.error.HTTPError as e:
            why = f"{e.code} {e.read().decode(errors='replace')[:300]}"
            if e.code < 500:
                raise RuntimeError(f"query: {why}")
        except (OSError, HTTPException, ValueError) as e:
            why = repr(e)
        if time.time() > deadline:
            raise RuntimeError(f"query: {why}")
        print(f"query: {why}, retrying", file=sys.stderr)
        time.sleep(0.5)


def balances():
    """{service key: balance} of every account."""
    rows = query("SELECT service_key, value_utf8 FROM state WHERE service_name = 'Acct' AND key = 'bal'")
    return {r["service_key"]: int(r["value_utf8"]) for r in rows}


def delivered(timeout=120):
    """Wait until no invocation is pending (plan 4.3, settled): one-way credits
    retried while the service was down are delivered only after their backoff.
    Returns (invocations still pending, seconds waited)."""
    t0 = time.time()
    while True:
        n = int(query("SELECT count(*) AS n FROM sys_invocation WHERE status <> 'completed'")[0]["n"])
        if not n or time.time() > t0 + timeout:
            return n, round(time.time() - t0, 1)
        time.sleep(0.2)


def pick(got, ids):
    return {x: got.get(key(x)) for x in ids}


def read_all(ids):
    return pick(balances(), ids)


def settled():
    """The image's balances before the service runs, so no queued credit or
    retried call can change them: read until two reads 1 s apart agree,
    since the partitions may still be replaying their logs."""
    prev, deadline = None, time.time() + 120
    while True:
        got = balances()
        if got == prev:
            return got
        if time.time() > deadline:
            raise RuntimeError("balances still change without the service")
        prev = got
        time.sleep(1)


def wait_serving():
    """An ingress call answers only once the partition has replayed its log.
    Before the service was registered there is nothing to wait for."""
    if not http(ADMIN, "/deployments")["deployments"]:
        return
    deadline = time.time() + 120
    while True:
        try:
            urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{INGRESS}/Acct/ready/get",
                                                          method="POST"), timeout=30).close()
            return
        except OSError as e:
            if 400 <= getattr(e, "code", 0) < 500 or time.time() > deadline:
                raise RuntimeError("ingress does not answer")
            time.sleep(0.5)


def load(rdir, resp_bench, acks, *bench):
    procs = server(rdir)
    try:
        http(ADMIN, "/deployments", {"uri": f"http://127.0.0.1:{SVC}"})
        return subprocess.run([resp_bench, "--restate", "--port", str(INGRESS), "--ack-log", acks, *bench],
                              timeout=3600).returncode
    finally:
        stop(procs)


def check(rdir, acks, start):
    waits = []

    def serve():
        # A credit retried while the service was down backs off up to a minute
        # (default-retry-policy); capped so settlement is not that slow.
        os.environ["RESTATE_DEFAULT_RETRY_POLICY__MAX_INTERVAL"] = "1s"
        procs = server(rdir, service=False)
        try:
            first = settled()
            time.sleep(15)
            again = balances()
            moved = {k: (first.get(k), v) for k, v in again.items() if first.get(k) != v}
            print(f"DIAG pre-service balances changed in 15 s after settled(): {len(moved)} "
                  f"{sorted(moved.items())[:5]}", file=sys.stderr)
            procs.append(start_service(rdir))
            wait_serving()
        except BaseException:
            stop(procs)
            raise

        def read(ids):
            waits.append(delivered())
            return read_all(ids)
        return lambda: stop(procs), read, lambda ids: pick(first, ids)
    rc = snc.check_with(acks, start, serve)
    print(f"pending invocations: first read waited {waits[0][1] if waits else None} s, "
          f"{waits[-1][0] if waits else None} left at the last read", file=sys.stderr)
    if rc == 0 and waits and waits[-1][0]:
        print(f"{waits[-1][0]} invocations still pending", file=sys.stderr)
        return 1
    return rc


if __name__ == "__main__":
    if sys.argv[1] == "load":
        sys.exit(load(*sys.argv[2:]))
    # Exit 1 means the mark lost writes; a harness failure must not look like one.
    try:
        rc = check(*sys.argv[2:])
    except Exception:
        traceback.print_exc()
        rc = 2
    if rc and os.environ.get("DLW_IMAGE_END_NS") in (None, os.environ["DLW_MARK_END_NS"]):
        with open(os.path.join(os.path.dirname(os.environ["DLW_MNT"]), "server.log")) as f:
            print("".join(f.readlines()[-30:]), file=sys.stderr)
    sys.exit(rc)
