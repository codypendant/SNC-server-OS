#!/usr/bin/env python3
"""snc_bench's lease source (docs/AFR_LEASE_BLOCKS_FIRST_START.md, slice 1): the stand-in authority only for a lone
run that names none. --leases and --lease-authority go together, and --replica-of needs both: otherwise exit 2
before the data directory is touched or any lease is asked for. A lone run restarts on the stand-in; a pair mints
from a real, named authority.

Usage: test_snc_bench_cli.py BUILD_DIR
"""
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import witness_state  # noqa: E402
from ports import free_ports  # noqa: E402

BUILD = sys.argv[1] if len(sys.argv) > 1 else "build"
BENCH = os.path.join(BUILD, "snc_bench")
RUN = ["--shards", "2", "--objects", "1000", "--seconds", "1", "--no-pin"]


def main():
    work = tempfile.mkdtemp(prefix="snc-bench-cli-")
    try:
        repl, fake, standby_admin = free_ports(3)
        asked = []
        lst = socket.create_server(("127.0.0.1", fake))
        lst.settimeout(0.2)
        stop = threading.Event()

        def accept():
            while not stop.is_set():
                try:
                    asked.append(lst.accept()[0])
                except OSError:
                    pass
        threading.Thread(target=accept, daemon=True).start()
        d = f"{work}/refused"
        pair = ["--replica-of", f"127.0.0.1:{repl}"]
        for what, extra, says in [
                ("ID 0", ["--lease-authority", "0"], "authority's ID"),
                ("ID not hex", ["--lease-authority", "xyz"], "authority's ID"),
                ("ID with trailing junk and a source",
                 ["--leases", f"127.0.0.1:{fake}", "--lease-authority", "1z"], "authority's ID"),
                ("ID too long", ["--lease-authority", "1" * 17], "authority's ID"),
                ("pair with an empty host", ["--replica-of", f":{repl}"], "HOST:PORT"),
                ("pair with no port", ["--replica-of", "127.0.0.1"], "HOST:PORT"),
                ("pair with port 0", ["--replica-of", "127.0.0.1:0"], "HOST:PORT"),
                ("pair with port 65536", ["--replica-of", "127.0.0.1:65536"], "HOST:PORT"),
                ("async with no pair", ["--async-replica"], "needs --replica-of"),
                ("empty source", ["--leases", "", "--lease-authority", "1"], "--leases takes"),
                ("source of a comma", ["--leases", ",", "--lease-authority", "1"], "--leases takes"),
                ("source with no port", ["--leases", "127.0.0.1", "--lease-authority", "1"], "--leases takes"),
                ("ID with no value", ["--lease-authority"], "missing value"),
                ("pair with an empty host, named authority",
                 ["--replica-of", f":{repl}", "--leases", f"127.0.0.1:{fake}", "--lease-authority", "1"],
                 "HOST:PORT")] + [
                (w, e, "go together") for w, e in [("pair naming none", pair),
                            ("pair with an ID only", pair + ["--lease-authority", "1"]),
                            ("pair with a source only", pair + ["--leases", f"127.0.0.1:{fake}"]),
                            ("a source only", ["--leases", f"127.0.0.1:{fake}"]),
                            ("an ID only", ["--lease-authority", "1"])]]:
            r = subprocess.run([BENCH, *RUN, "--data-dir", d, *extra], capture_output=True, text=True, timeout=60)
            assert r.returncode == 2 and says in r.stderr, (what, r.returncode, r.stdout, r.stderr)
            assert not os.path.exists(d), what
        stop.set()
        lst.close()
        assert not asked, f"{len(asked)} lease requests"
        print("refusals: 19 malformed or partial lease and replica options exit 2, no directory, no lease request")

        for _ in range(2):
            r = subprocess.run([BENCH, *RUN, "--data-dir", f"{work}/lone"], capture_output=True, text=True,
                               timeout=300)
            assert r.returncode == 0, r.stdout + r.stderr
            shutil.rmtree(f"{work}/lone")
        print("lone: two runs on the stand-in authority, each with its restart")

        auth = witness_state.Authority(BUILD, work)
        procs = []
        try:
            b = subprocess.Popen([BENCH, *RUN, "--data-dir", f"{work}/p", *pair, *auth.args], stdout=subprocess.PIPE,
                                 stderr=subprocess.STDOUT, text=True)
            procs.append(b)
            line = b.stdout.readline()
            while line.startswith("snc: superblock placement"):
                line = b.stdout.readline()
            uuid = re.match(r"space (\w+)", line)
            assert uuid, line + b.stdout.read()
            sb = subprocess.Popen([f"{BUILD}/snc_server", "--shards", "2", "--objects", "1000", "--data-dir",
                                   f"{work}/s", "--standby", str(repl), "--admin-port", str(standby_admin),
                                   "--space-uuid", uuid[1], *auth.args], stdout=subprocess.DEVNULL,
                                  stderr=subprocess.DEVNULL)
            procs.append(sb)
            out = b.communicate(timeout=300)[0]
            assert b.returncode == 0, out
        finally:
            for p in procs:
                if p.poll() is None:
                    p.kill()
                    p.wait()
            auth.stop()
        r = subprocess.run([BENCH, *RUN, "--data-dir", f"{work}/p"], capture_output=True, text=True, timeout=60)
        assert r.returncode != 0 and "not the one this directory took blocks from" in r.stderr, r.stdout + r.stderr
        print("pair: minted from the named authority, the standby linked; a lone run on its directory refused")
        print("test_snc_bench_cli: ok")
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
