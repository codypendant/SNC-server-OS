#!/usr/bin/env python3
"""PostgreSQL with bench/postgres/schema.sql under bench/durability/dlw.py run,
with the same mark check as snc.py.

  load   initdb on $DLW_MNT/pg (fsync, synchronous_commit and
         full_page_writes on), the schema, and resp_bench --pg with
         --ack-log ACKS and the given arguments
  check  PostgreSQL crash recovery on the replayed data, and a read of every
         account in ACKS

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

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import snc  # noqa: E402

SCHEMA = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "postgres", "schema.sql")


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
    port = random.randrange(20000, 32000)
    log = open(os.path.join(os.path.dirname(os.environ["DLW_MNT"]), "server.log"), "a")
    proc = subprocess.Popen([f"{pgbin}/postgres", "-D", d, "-p", str(port), "-c", "listen_addresses=127.0.0.1",
                             "-c", "unix_socket_directories=", "-c", "fsync=on", "-c", "synchronous_commit=on",
                             "-c", "full_page_writes=on", "-c", "shared_buffers=256MB"], stdout=log, stderr=log, **AS_PG)
    if not snc.wait_port(port, proc, 120):
        proc.kill()
        print("postgres did not start", file=sys.stderr)
        sys.exit(2)
    return proc, port


def stop(proc):
    proc.send_signal(signal.SIGINT)
    proc.wait()


def psql(pgbin, port, *argv):
    return subprocess.run([f"{pgbin}/psql", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-h", "127.0.0.1", "-p", str(port),
                           "-U", "postgres", "-d", "postgres", *argv], capture_output=True, text=True, check=True).stdout


def read_all(pgbin, port, ids):
    """{id: balance or None}."""
    got = {}
    for line in psql(pgbin, port, "-At", "-F", " ", "-c", "SELECT encode(k, 'hex'), bal FROM acct").splitlines():
        k, bal = line.split()
        got[k] = int(bal)
    return {x: got.get(struct.pack("<QQ", int(x[:16], 16), int(x[16:], 16)).hex()) for x in ids}


def load(pgbin, resp_bench, acks, *bench):
    proc, port = server(pgbin)
    try:
        psql(pgbin, port, "-f", SCHEMA)
        conn = f"host=127.0.0.1 port={port} user=postgres dbname=postgres"
        return subprocess.run([resp_bench, "--pg", conn, "--ack-log", acks, *bench], timeout=600).returncode
    finally:
        stop(proc)


def check(pgbin, acks, start):
    def serve():
        proc, port = server(pgbin)
        return lambda: stop(proc), lambda ids: read_all(pgbin, port, ids)
    return snc.check_with(acks, start, serve)


if __name__ == "__main__":
    sys.exit(load(*sys.argv[2:]) if sys.argv[1] == "load" else check(*sys.argv[2:]))
