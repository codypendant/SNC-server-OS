#!/usr/bin/env python3
"""PostgreSQL with bench/postgres/schema.sql under bench/durability/dlw.py run,
with the same mark check as snc.py.

  load   initdb on $DLW_MNT/pg (fsync, synchronous_commit and
         full_page_writes on), the schema, and resp_bench --pg with
         --ack-log ACKS and the given arguments
  check  PostgreSQL crash recovery on the replayed data, and a read of every
         account in ACKS

PG_OUTBOX=WORKERS,BATCH,IDLE_MS selects the B2 transactional outbox
(bench/postgres/outbox.sql): transfers queue their credit, and WORKERS
outbox_worker sessions apply queued credits during the load and again after
recovery, before and while the check reads.

PostgreSQL runs as the user postgres. PGBIN is its bin directory.
Usage: pg.py load PGBIN RESP_BENCH ACKS RESP_BENCH_ARG...
       pg.py check PGBIN ACKS START_BALANCE
"""
import os
import pwd
import random
import signal
import struct
import subprocess
import sys
import time
import traceback

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import snc  # noqa: E402

SCHEMA = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "postgres", "schema.sql")
OUTBOX = os.path.join(os.path.dirname(SCHEMA), "outbox.sql")


AS_PG = {"user": "postgres", "group": "postgres"} if os.geteuid() == 0 else {}


def server(pgbin):
    d = os.path.join(os.environ["DLW_MNT"], "pg")
    if not os.path.exists(d):
        os.makedirs(d)
        if os.geteuid() == 0:
            pw = pwd.getpwnam("postgres")
            os.chown(d, pw.pw_uid, pw.pw_gid)
        subprocess.run([f"{pgbin}/initdb", "-A", "trust", "-U", "postgres", "-D", d], check=True,
                       stdout=subprocess.DEVNULL, **AS_PG)
    else:
        # The replayed image keeps the crashed server's pid file.
        try:
            os.remove(os.path.join(d, "postmaster.pid"))
        except FileNotFoundError:
            pass
    port = random.randrange(20000, 32000)
    log = open(os.path.join(os.path.dirname(os.environ["DLW_MNT"]), "server.log"), "a")
    proc = subprocess.Popen([f"{pgbin}/postgres", "-D", d, "-p", str(port), "-c", "listen_addresses=127.0.0.1",
                             "-c", "unix_socket_directories=", "-c", "fsync=on", "-c", "synchronous_commit=on",
                             "-c", "full_page_writes=on", "-c", "shared_buffers=256MB"], stdout=log, stderr=log, **AS_PG)
    # The port opens before crash recovery ends; wait until queries are accepted.
    deadline = time.time() + 300
    while proc.poll() is None and time.time() < deadline:
        if subprocess.run([f"{pgbin}/pg_isready", "-q", "-h", "127.0.0.1", "-p", str(port), "-U", "postgres"]).returncode == 0:
            return proc, port
        time.sleep(0.2)
    proc.kill()
    print("postgres did not start", file=sys.stderr)
    sys.exit(2)


def stop(proc):
    proc.send_signal(signal.SIGINT)
    proc.wait()


def workers(pgbin, port):
    """The outbox workers of $PG_OUTBOX, or none."""
    if not os.environ.get("PG_OUTBOX"):
        return []
    n, batch, idle = os.environ["PG_OUTBOX"].split(",")
    return [subprocess.Popen([f"{pgbin}/psql", "-X", "-q", "-h", "127.0.0.1", "-p", str(port), "-U", "postgres",
                              "-d", "postgres", "-c", f"CALL outbox_worker({int(batch)}, {int(idle)})"],
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) for _ in range(int(n))]


def stop_all(proc, ws):
    for w in ws:
        w.kill()
        w.wait()
    stop(proc)


def psql(pgbin, port, *argv):
    p = subprocess.run([f"{pgbin}/psql", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-h", "127.0.0.1", "-p", str(port),
                        "-U", "postgres", "-d", "postgres", *argv], capture_output=True, text=True)
    if p.returncode:
        raise RuntimeError(f"psql: {p.stderr.strip()}")
    return p.stdout


def read_all(pgbin, port, ids):
    """{id: balance or None}."""
    got = {}
    try:
        rows = psql(pgbin, port, "-At", "-F", " ", "-c", "SELECT encode(k, 'hex'), bal FROM acct")
    except RuntimeError as e:
        # A mark taken before the schema was loaded: no accounts yet.
        if 'relation "acct" does not exist' not in str(e):
            raise
        rows = ""
    for line in rows.splitlines():
        k, bal = line.split()
        got[k] = int(bal)
    return {x: got.get(struct.pack("<QQ", int(x[:16], 16), int(x[16:], 16)).hex()) for x in ids}


def load(pgbin, resp_bench, acks, *bench):
    proc, port = server(pgbin)
    ws = []
    try:
        psql(pgbin, port, "-f", SCHEMA)
        outbox = bool(os.environ.get("PG_OUTBOX"))
        if outbox:
            psql(pgbin, port, "-f", OUTBOX)
            ws = workers(pgbin, port)
        conn = f"host=127.0.0.1 port={port} user=postgres dbname=postgres"
        return subprocess.run([resp_bench, "--pg", conn, *(["--pg-outbox"] if outbox else []), "--ack-log", acks,
                               *bench], timeout=600).returncode
    finally:
        stop_all(proc, ws)


def check(pgbin, acks, start):
    def serve():
        proc, port = server(pgbin)
        ws = workers(pgbin, port)
        return lambda: stop_all(proc, ws), lambda ids: read_all(pgbin, port, ids)
    return snc.check_with(acks, start, serve)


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
