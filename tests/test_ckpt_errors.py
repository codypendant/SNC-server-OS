#!/usr/bin/env python3
"""A disk that refuses one call of a checkpoint (tests/fail_files.c): the server ends (spec C7), says what failed, and the
next start has every write that was acknowledged. tests/run_on_engine.py runs it on snc_rs_server too.

Usage: test_ckpt_errors.py BUILD_DIR"""
import os
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading

import test_fail_closed as fc
import witness_state
from ports import free_ports

BUILD = os.path.abspath(sys.argv[1])
RUST = os.path.basename(os.path.realpath(f"{BUILD}/snc_server")) == "snc_rs_server"
SHARDS = 2
PORTS = free_ports(2)  # the same for every start: tests that run beside this one probe for theirs
BATCH = 64  # a log segment fills in seconds
# The call, part of the path, and what each server says of it.
CASES = [
    ("open", "part-001", "create checkpoint part failed", "creating checkpoint part"),
    ("write", "part-001", "checkpoint write failed", "writing checkpoint part"),
    ("short", "part-001", "checkpoint short write", None),  # Rust writes the rest
    ("sync", "part-001", "checkpoint fdatasync failed", "syncing checkpoint part"),
    ("open", "/manifest", "open manifest failed", "manifest"),
    ("write", "/manifest", "manifest", "manifest"),
    ("sync", "/manifest", "manifest", "manifest"),
    ("rename", "/manifest", "rename manifest failed", "manifest"),
    ("sync", "/ckpt$", "fsync", "checkpoint failed"),
    ("write", "/superblock", "superblock", "checkpoint failed"),
    ("sync", "/superblock", "superblock", "checkpoint failed"),
    ("open", "/spare.tmp", "create WAL spare failed", "next WAL segment"),
    ("sync", "/spare.tmp", "spare.tmp", "WAL segment"),
    ("rename", ".wal", "rename WAL s", "segment"),
]


class Server:
    def __init__(self, d, lease, log, *flags, env=None):
        self.base, self.admin = PORTS
        self.log = open(log, "w+")
        self.p = subprocess.Popen(
            [f"{BUILD}/snc_server", "--shards", str(SHARDS), "--port", str(self.base), "--admin-port",
             str(self.admin), "--data-dir", d, *lease, *flags],
            stdout=self.log, stderr=subprocess.STDOUT, env=os.environ | (env or {}))
        fc.wait(lambda: fc.ask(self.admin, "HEALTH", 1) or self.p.poll() is not None, "a start")

    def said(self):
        self.log.seek(0)
        return self.log.read()

    def end(self):
        self.p.send_signal(signal.SIGTERM)
        self.p.wait()
        self.log.close()


def load(node, oid, done):
    """Deposits, a batch at a time, until the server is gone: how many were answered, and how many sent."""
    one = struct.pack("<IBBHIIQ16sQqQ", 64, 1, 0, 0, fc.OP_DEPOSIT, 0, 1, fc.oid_bytes(oid), 0, 1, 1)
    try:
        with socket.create_connection(("127.0.0.1", node.base), 10) as c, c.makefile("rb") as answers:
            while True:
                done[1] += BATCH
                c.sendall(one * BATCH)
                for _ in range(BATCH):
                    head = answers.read(48)
                    if len(head) < 48:
                        return
                    length, _, _, status = struct.unpack_from("<IBBH", head)
                    assert status == fc.OK and len(answers.read(length - 48)) == length - 48, status
                    done[0] += 1
    except OSError:
        pass


def case(work, lease, lib, seed, ids, call, text, said):
    d = f"{work}/d"
    shutil.copytree(seed, d)
    env = {"LD_PRELOAD": lib, "DATA": d, "FAIL": f"{call} {text}", "ARMED": f"{work}/armed"}
    node = Server(d, lease, f"{work}/log", "--checkpoint-s", "0.3", env=env)
    counts = [[0, 0] for _ in ids]
    threads = [threading.Thread(target=load, args=(node, i, c)) for i, c in zip(ids, counts)]
    try:
        for t in threads:
            t.start()
        fc.wait(lambda: all(c[0] > 1000 for c in counts), "a load")
        open(env["ARMED"], "w").close()
        if said:
            assert node.p.wait(20) == -signal.SIGABRT, node.p.returncode
        else:
            fc.wait(lambda: "failed " in node.said() and fc.ask(node.admin, "HEALTH", 1), "the call")
            node.end()
    finally:
        node.p.kill()
        node.p.wait()
        for t in threads:
            t.join()
    os.unlink(env["ARMED"])
    if said:
        out = node.said()
        after = out.partition("failed ")[2].partition("\n")[2]
        assert said in after, (call, text, out)
        node.log.close()
    node = Server(d, lease, f"{work}/log", "--checkpoint-s", "0.3")
    try:
        assert node.p.poll() is None, node.said()
        for i, (acked, sent) in zip(ids, counts):
            st, b = fc.balance(node.base, i)
            assert st == fc.OK and acked <= b - 1000 <= sent, (call, text, b, acked, sent)
        begun = lambda: "checkpoint: " in node.said()  # noqa: E731
        fc.wait(begun, "a checkpoint after it")
    finally:
        node.end()
    shutil.rmtree(d)
    print(f"{call} {text}: ended, {sum(c[0] for c in counts)} writes kept" if said else f"{call} {text}: goes on")


def main(work, lease):
    lib = f"{work}/fail_files.so"
    src = os.path.join(os.path.dirname(os.path.abspath(__file__)), "fail_files.c")
    subprocess.run(["cc", "-shared", "-fPIC", "-o", lib, src, "-ldl"], check=True)
    seed = f"{work}/seed"
    node = Server(seed, lease, f"{work}/log")
    try:
        ids = [create(node.base + s) for s in range(SHARDS)]
    finally:
        node.end()
    for call, text, cxx, rust in CASES:
        case(work, lease, lib, seed, ids, call, text, rust if RUST else cxx)
    print("ok")


def create(port):
    args = struct.pack("<qQBB6s64s96s", 1000, 1, 1, 1, b"", b"e", b"n")
    st, _, oid, _ = fc.request(port, 2, fc.ACCOUNT, args=args)
    assert st == fc.OK, st
    return "{:016x}{:016x}".format(*struct.unpack("<QQ", oid))


if __name__ == "__main__":
    work = tempfile.mkdtemp(prefix="snc-ckpt-err-")
    auth = witness_state.Authority(BUILD, work)
    try:
        main(work, auth.args)
    finally:
        auth.stop()
        shutil.rmtree(work, ignore_errors=True)
