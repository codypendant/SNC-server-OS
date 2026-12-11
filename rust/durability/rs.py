#!/usr/bin/env python3
"""bench/durability/snc.py's load and check against the Rust shard (rust/src/bin/snc_rs_server.rs): one shard, no
checkpoints, so net_bench runs with --transfer 0.

Usage: rs.py load SERVER NET_BENCH ACKS NET_BENCH_ARG...
       rs.py check SERVER ACKS START_BALANCE
"""
import os
import random
import subprocess
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../bench/durability"))
from snc import check_with, read_all, wait_port  # noqa: E402


def server(binary):
    port = random.randrange(20000, 32000, 16)
    log = open(os.path.join(os.path.dirname(os.environ["DLW_MNT"]), "server.log"), "a")
    proc = subprocess.Popen([binary, "--port", str(port), "--data-dir", os.path.join(os.environ["DLW_MNT"], "data")],
                            stdout=log, stderr=log)
    if not wait_port(port, proc):
        proc.kill()
        print("snc_rs_server did not start", file=sys.stderr)
        sys.exit(2)
    return proc, port


def stop(proc):
    proc.terminate()
    proc.wait()


def load(binary, net_bench, acks, *bench):
    proc, port = server(binary)
    try:
        return subprocess.run([net_bench, "--port", str(port), "--ack-log", acks, *bench], timeout=600).returncode
    finally:
        stop(proc)


def check(binary, acks, start):
    def serve():
        proc, port = server(binary)
        return lambda: stop(proc), lambda ids: read_all(port, ids)
    return check_with(acks, start, serve)


if __name__ == "__main__":
    sys.exit(load(*sys.argv[2:]) if sys.argv[1] == "load" else check(*sys.argv[2:]))
