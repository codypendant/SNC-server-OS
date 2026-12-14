#!/usr/bin/env python3
"""AFR-R-37 reproduction: a well-formed DIR/history with N streams, on a real snc_server restart.

A server starts on an empty data directory, creates one account and stops. DIR/history is then replaced by a file
with a valid magic, id and checksum and N zero entries, and the server is started again. It must either serve or
refuse to start within the deadline; still running without serving is the hang.

Usage: repro.py PATH/snc_server [N ...]   (default N: 65535 65536)   Exit 0 = ran.
"""
import os
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time

DEADLINE_S = 20


def crc32c(data):
    crc = 0xFFFFFFFF
    for b in data:
        crc ^= b
        for _ in range(8):
            crc = (crc >> 1) ^ (0x82F63B78 & -(crc & 1))
    return crc ^ 0xFFFFFFFF


def history(n):
    head = b"SNCHIST1" + os.urandom(16) + struct.pack("<II", n, 0) + b"\0" * (8 * n)
    return head + struct.pack("<I", crc32c(head))


def start(binary, data, port, log):
    return subprocess.Popen([binary, "--shards", "1", "--objects", "4096", "--port", str(port), "--data-dir", data],
                            stdout=log, stderr=subprocess.STDOUT)


def serving(port):
    """A TOPOLOGY request answered."""
    try:
        with socket.create_connection(("127.0.0.1", port), 0.2) as s:
            s.settimeout(0.5)
            s.sendall(struct.pack("<IBBHIIQ16sQ", 48, 4, 0, 0, 0, 0, 1, b"\0" * 16, 0))
            return len(s.recv(48)) > 0
    except OSError:
        return False


def run(binary, n):
    work = tempfile.mkdtemp(prefix="snc-r37-")
    data, port = f"{work}/data", 28000 + os.getpid() % 3000
    with open(f"{work}/server.log", "w+") as log:
        p = start(binary, data, port, log)
        while not serving(port):
            assert p.poll() is None, "first start failed"
            time.sleep(0.05)
        p.terminate()
        p.wait(30)
        with open(f"{data}/history", "wb") as f:
            f.write(history(n))
        p = start(binary, data, port + 1, log)
        t0, out = time.time(), None
        while time.time() - t0 < DEADLINE_S:
            if p.poll() is not None:
                out = f"refused to start (exit {p.returncode})"
                break
            if serving(port + 1):
                out = "serving"
                break
            time.sleep(0.05)
        if out is None:
            out = f"HANG: running, not serving after {DEADLINE_S} s, CPU {cpu(p.pid)}"
        if p.poll() is None:
            p.kill()
            p.wait()
        log.seek(0)
        tail = [l.strip() for l in log.read().splitlines() if "history" in l or "fatal" in l.lower()][-1:]
    shutil.rmtree(work)
    print(f"N={n}: {out} ({time.time() - t0:.1f} s){'; log: ' + tail[0] if tail else ''}")


def cpu(pid):
    f = open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split()
    return f"{(int(f[11]) + int(f[12])) / os.sysconf('SC_CLK_TCK'):.1f} s"


if __name__ == "__main__":
    if len(sys.argv) < 2:
        print(__doc__, file=sys.stderr)
        sys.exit(2)
    for n in [int(x) for x in sys.argv[2:]] or [65535, 65536]:
        run(os.path.abspath(sys.argv[1]), n)
