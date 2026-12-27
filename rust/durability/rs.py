#!/usr/bin/env python3
"""bench/durability/snc.py's load and check against the Rust shard (rust/src/bin/snc_rs_server.rs): one shard, no
checkpoints, so net_bench runs with --transfer 0.

Usage: rs.py load SERVER NET_BENCH ACKS NET_BENCH_ARG...
       rs.py check SERVER ACKS START_BALANCE
"""
import os
import subprocess
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../bench/durability"))
from snc import check_with, free_ports, read_all, spawn  # noqa: E402


# The server needs a lease authority named (C++ too); it does not ask it for IDs yet.
ARGS = ["--shards", "1", "--leases", "127.0.0.1:1", "--lease-authority", "1"]


def server(binary):
    port = free_ports(1)[0]
    data = os.path.join(os.environ["DLW_MNT"], "data")
    return spawn([binary, *ARGS, "--port", str(port), "--data-dir", data], [port],
                 "snc_rs_server"), port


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
