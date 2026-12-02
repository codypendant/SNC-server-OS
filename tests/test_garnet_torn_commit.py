#!/usr/bin/env python3
"""Garnet 2.2.13 AOF recovery defect (docs/handoff/DC1_Harness_Slice6_Review.md).

A commit record cut off after its length and version words at the end of
aof.log.0 is read with zeros for the rest, passes validation as a commit with
UntilAddress 0, and recovery then discards the whole log. This writes such a
record after the last record of a real AOF and checks that Garnet recovers
everything without it and nothing with it; the version 0 and 2 variants are
rejected and must recover everything. If an upgraded Garnet fixes the defect,
this test fails and the finding must be revisited.

Usage: test_garnet_torn_commit.py GARNET
"""
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "bench", "durability"))
import snc  # noqa: E402

GARNET = sys.argv[1]
FLAGS = ["--aof", "--aof-commit-freq", "0", "--aof-commit-wait", "--device-type", "FileStream", "--memory", "1g",
         "--index", "64m", "--logger-level", "Debug"]


def start(d, *extra, out=subprocess.PIPE):
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    return subprocess.Popen([GARNET, "--bind", "127.0.0.1", "--port", str(port), "--checkpointdir", d, *FLAGS, *extra],
                            stdout=out, stderr=subprocess.STDOUT, text=True), port


def recover(src, record):
    d = tempfile.mkdtemp(prefix="snc-torn-")
    shutil.copytree(src, d, dirs_exist_ok=True)
    if record:
        with open(f"{d}/AOF/aof.log.0", "r+b") as f:
            f.seek(END)
            f.write(record)
    p, _ = start(d, "--recover")
    tail = next((int(m.group(1)) for line in p.stdout if (m := re.search(r"tail address = (\d+)", line))), None)
    p.kill()
    p.wait()
    shutil.rmtree(d)
    return tail


src = tempfile.mkdtemp(prefix="snc-torn-src-")
p, port = start(src, out=subprocess.DEVNULL)
assert snc.wait_port(port, p, 120)
with socket.create_connection(("127.0.0.1", port)) as s:
    f = s.makefile("rb")
    s.sendall(b"".join(b"*3\r\n$3\r\nSET\r\n$2\r\nk%d\r\n$1\r\nv\r\n" % (i % 10) for i in range(100)))
    assert all(f.readline() == b"+OK\r\n" for _ in range(100))
p.kill()
p.wait()
END = recover(src, b"")
assert END and END > 64, END
cases = {"none": b"", "version 1": bytes.fromhex("d8ffffff01000000"), "version 0": bytes.fromhex("d8ffffff00000000"),
         "version 2": bytes.fromhex("d8ffffff02000000")}
got = {k: recover(src, v) for k, v in cases.items()}
shutil.rmtree(src)
print(got, "end", END)
assert got == {"none": END, "version 1": 64, "version 0": END, "version 2": END}, got
print("torn commit record at the AOF end discards the whole log (defect present)")
