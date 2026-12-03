#!/usr/bin/env python3
"""The B2 outbox workers must commit synchronously (Codex freeze review, issue 1).

1. outbox_worker refuses to run with synchronous_commit off.
2. pg.py's workers run (the refusal would end them) and deliver a credit.
3. Why it matters: a credit committed with synchronous_commit off is visible
   to another session, the settlement probe's position, and is then lost by
   a crash; committed with it on, a credit seen is a credit kept. The WAL
   writer is slowed and the committing session stays open, so the
   asynchronous commit is still in WAL buffers when the server crashes.

Usage: test_pg_outbox_sync.py PGBIN
"""
import os
import pwd
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "bench", "durability"))
import pg  # noqa: E402

PGBIN = sys.argv[1]
AS_PG = pg.AS_PG
A, B = "'\\x01'::bytea", "'\\x02'::bytea"


def start(d):
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    p = subprocess.Popen([f"{PGBIN}/postgres", "-D", d, "-p", str(port), "-c", "listen_addresses=127.0.0.1",
                          "-c", "unix_socket_directories=", "-c", "fsync=on", "-c", "synchronous_commit=on",
                          "-c", "wal_writer_delay=10s", "-c", "wal_writer_flush_after=1000000",
                          "-c", "bgwriter_lru_maxpages=0", "-c", "autovacuum=off", "-c", "checkpoint_timeout=1h"],
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True, **AS_PG)
    for _ in range(300):
        if subprocess.run([f"{PGBIN}/pg_isready", "-q", "-h", "127.0.0.1", "-p", str(port)]).returncode == 0:
            return p, port
        time.sleep(0.1)
    sys.exit("postgres did not start")


def crash(p):
    os.killpg(p.pid, signal.SIGKILL)
    p.wait()
    time.sleep(0.5)


def sql(port, q, opts=None):
    env = dict(os.environ, PGOPTIONS=opts) if opts else os.environ
    r = subprocess.run([f"{PGBIN}/psql", "-X", "-q", "-At", "-v", "ON_ERROR_STOP=1", "-h", "127.0.0.1", "-p", str(port),
                        "-U", "postgres", "-d", "postgres", "-c", q], capture_output=True, text=True, env=env)
    return r.returncode, r.stdout.strip(), r.stderr.strip()


def bal(port):
    return int(sql(port, f"SELECT bal FROM acct WHERE k = {B}")[1])


def main():
    work = tempfile.mkdtemp(prefix="snc-pgsync-")
    os.environ["DLW_MNT"] = os.path.join(work, "mnt")
    d = os.path.join(os.environ["DLW_MNT"], "pg")
    os.makedirs(d)
    if os.geteuid() == 0:
        pw = pwd.getpwnam("postgres")
        for x in (work, os.environ["DLW_MNT"], d):
            os.chown(x, pw.pw_uid, pw.pw_gid)
    subprocess.run([f"{PGBIN}/initdb", "-A", "trust", "-U", "postgres", "-D", d], check=True,
                   stdout=subprocess.DEVNULL, **AS_PG)
    p, port = start(d)
    fails = []
    try:
        for f in (pg.SCHEMA, pg.OUTBOX):
            assert subprocess.run([f"{PGBIN}/psql", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-h", "127.0.0.1", "-p",
                                   str(port), "-U", "postgres", "-d", "postgres", "-f", f],
                                  capture_output=True).returncode == 0
        sql(port, f"INSERT INTO acct VALUES ({A}, 1000, ''), ({B}, 0, '')")

        rc, _, err = sql(port, "CALL outbox_worker(10, 1)", "-c synchronous_commit=off")
        print(f"1. worker with synchronous_commit off: rc {rc}, {err.splitlines()[0] if err else ''}")
        if rc == 0 or "needs synchronous_commit = on" not in err:
            fails.append("1")

        os.environ["PG_OUTBOX"] = "2,10,1"
        ws = pg.workers(PGBIN, port)
        sql(port, f"SELECT xfer_outbox({A}, {B}, 5)")
        deadline = time.time() + 10
        while bal(port) != 5 and time.time() < deadline:
            time.sleep(0.05)
        alive = all(w.poll() is None for w in ws)
        print(f"2. pg.py workers alive {alive}, credit delivered {bal(port) == 5}")
        if not alive or bal(port) != 5:
            fails.append("2")
        for w in ws:
            w.kill()
            w.wait()
        # Killing psql leaves its backend running the CALL.
        sql(port, "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE query LIKE 'CALL outbox_worker%'")
        while sql(port, "SELECT count(*) FROM pg_stat_activity WHERE query LIKE 'CALL outbox_worker%'")[1] != "0":
            time.sleep(0.05)

        for mode, kept in (("off", False), ("on", True)):
            before = bal(port)
            sql(port, f"SELECT xfer_outbox({A}, {B}, 7)")
            # After the first crash the lost delivery is queued again.
            owed = int(sql(port, "SELECT sum(amt) FROM outbox")[1])
            # The committing session stays open: a backend that exits flushes WAL.
            c = subprocess.Popen([f"{PGBIN}/psql", "-X", "-q", "-h", "127.0.0.1", "-p", str(port), "-U", "postgres",
                                  "-d", "postgres"], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                                 stderr=subprocess.DEVNULL, text=True,
                                 env=dict(os.environ, PGOPTIONS=f"-c synchronous_commit={mode}"))
            c.stdin.write("WITH b AS (DELETE FROM outbox RETURNING dst, amt) "
                          f"UPDATE acct SET bal = bal + (SELECT sum(amt) FROM b) WHERE k = {B};\n")
            c.stdin.flush()
            deadline = time.time() + 5
            while bal(port) == before and time.time() < deadline:
                time.sleep(0.01)
            seen = bal(port)
            crash(p)
            c.kill()
            c.wait()
            p, port = start(d)
            after = bal(port)
            print(f"3. credit committed with synchronous_commit {mode}: seen {seen - before}, "
                  f"after crash {after - before}")
            if seen - before != owed or (after - before == owed) != kept:
                fails.append(f"3 {mode}")
    finally:
        crash(p)
        shutil.rmtree(work, ignore_errors=True)
    print("FAIL " + ", ".join(fails) if fails else "PASS")
    sys.exit(1 if fails else 0)


main()
