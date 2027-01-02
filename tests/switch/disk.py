#!/usr/bin/env python3
"""Gate 3 of docs/RUST_DEFAULT_PLAN.md, the disk: log that is kept for the other copy stays under its limit, and is given
back. A primary of one shard writes at full speed while its standby is away for longer than the limit of 16 GiB lasts, while
a new one is seeded, and while that one stands still in the middle of it. It takes about ten minutes and 20 GiB.

  disk.py BUILD NET_BENCH [--dir DIR]

Exit 0: passed."""
import argparse
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from hours import disk  # noqa: E402
import socket  # noqa: E402

MIB = 2**20
OBJECTS = 20000
SPARE, LIMIT = 256, 16 * 1024  # MiB; spare: what is written between two checkpoints


def main():
    p = argparse.ArgumentParser()
    p.add_argument("build")
    p.add_argument("bench")
    p.add_argument("--dir")
    o = p.parse_args()
    work = tempfile.mkdtemp(prefix="snc-disk-", dir=o.dir)
    socks = [socket.socket() for _ in range(7)]
    for s in socks:
        s.bind(("127.0.0.1", 0))
    port, admin, repl, seed, admin2, wit, port2 = (s.getsockname()[1] for s in socks)
    for s in socks:
        s.close()
    procs, t0, peak = {}, time.time(), 0
    server = [f"{o.build}/snc_server", "--shards", 1, "--objects", 2 * OBJECTS, "--checkpoint-s", 2,
              "--replica-timeout-ms", 2000, "--accept-acked-write-loss",
              "--leases", f"127.0.0.1:{wit}", "--lease-authority"]

    def run(name, *args):
        with open(f"{work}/{name}.log", "a") as out:
            procs[name] = subprocess.Popen([str(a) for a in args], stdout=out, stderr=out)

    def ask(verb, at=admin):
        try:
            with socket.create_connection(("127.0.0.1", at), 5) as s:
                s.sendall(f"{verb}\n".encode())
                return dict(x.split("=", 1) for x in s.makefile().readline().split() if "=" in x)
        except OSError:
            return {}

    def size():
        nonlocal peak
        now = disk(f"{work}/p")
        peak = max(peak, now)
        return now / MIB

    def until(what, done, limit=60):
        end = time.time() + limit
        while not done():
            size()
            for n in ("p", "load"):
                assert n not in procs or procs[n].poll() is None, f"{n} ended"
            assert time.time() < end, f"timed out: {what}"
            time.sleep(0.1)
        print(f"[{time.time() - t0:6.1f}] {what}: {size():.0f} MiB, the most until now {peak / MIB:.0f}", flush=True)

    def standby(*how):
        run("s", *server, "--data-dir", f"{work}/s", "--standby", repl, "--port", port2, "--admin-port", admin2, *how)

    rc = 1
    try:
        run("w", f"{o.build}/snc_witness", "--port", wit, "--state", f"{work}/w", "--new-state", 1)
        for _ in range(50):
            got = subprocess.run([f"{o.build}/snc_ctl", "--control", f"127.0.0.1:{wit}", "lease-authority"], capture_output=True, text=True)
            if got.returncode == 0:
                break
            time.sleep(0.1)
        server.append(got.stdout.strip())
        run("p", *server, "--data-dir", f"{work}/p", "--port", port, "--admin-port", admin, "--seed-port", seed,
            "--replica-of", f"127.0.0.1:{repl}")
        until("the primary is up", lambda: ask("HEALTH"))
        def seeded():
            standby("--space-uuid", ask("STATUS")["uuid"], "--seed-from", f"127.0.0.1:{seed}")

        def linked():
            f = ask("STATUS")
            return f.get("live") == "1" and f.get("degraded") == "0"

        seeded()
        until("the standby is there", linked)
        run("load", o.bench, "--port", port, "--threads", 2, "--objects", OBJECTS, "--seconds", 100000, "--route", "owner",
            "--reads", 0, "--depth", 128, "--ids", f"{work}/ids")
        end = time.time() + 10
        until("both copies under load", lambda: time.time() > end)
        before = peak

        procs["s"].kill()
        away = time.time()
        until("the standby is away, and the limit almost reached", lambda: size() > before / MIB + 0.97 * LIMIT, 3600)
        end = time.time() + (time.time() - away) / 5
        until("a fifth of that longer", lambda: time.time() > end, 7200)
        most = before / MIB + LIMIT + SPARE
        assert peak / MIB <= most, f"more than {most:.0f} MiB"

        # Not the old one again: a primary that was asked for records it no longer has dials no standby until it is restarted.
        procs["s"].wait()
        shutil.rmtree(f"{work}/s")
        peak = 0
        seeded()
        until("a new one has begun", lambda: os.path.isdir(f"{work}/s"))
        procs["s"].send_signal(signal.SIGSTOP)
        end = time.time() + 5
        until("it stood still for 5 s", lambda: time.time() > end)
        procs["s"].send_signal(signal.SIGCONT)
        until("it is there", linked, 600)
        until("the log is given back", lambda: size() <= before / MIB + SPARE)
        assert peak / MIB <= most, f"more than {most:.0f} MiB"
        rc = 0
    finally:
        for q in procs.values():
            q.kill()
            q.wait()
        for n in ("p", "s", "load"):
            if rc and n in procs:
                with open(f"{work}/{n}.log") as f:
                    print(n, *[x for x in f if not x.startswith("checkpoint")][-15:])
        shutil.rmtree(work)
    sys.exit(rc)


if __name__ == "__main__":
    main()
