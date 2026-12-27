#!/usr/bin/env python3
"""The command line, admin port and stop of one durable shard, the same on snc_server and snc_rs_server
(run_on_engine.py starts it on either).

  c1 refused at parse or before the engine starts: exit 2 with the reason, nothing written
  c2 --space-uuid on a new directory: exit 1, nothing written (N1); on an existing one: starts
  c3 a node starts, prints its startup and space lines, answers HEALTH and STATUS, and refuses what it is not;
     SIGINT and SIGTERM end it with status 0; its space and an acknowledged object outlive a restart
  c3 also: a bare relative --data-dir, both ports on --host alone, SIGUSR1 ignored
  c4 a second node on the same directory, or on an admin port in use, exits 1
  c5 the admin port: no answer to half a line, which is closed after 500 ms; a line over 64 KiB is refused; bytes
     after the line are ignored; HEALTH answers while 300 connections send nothing
  c6 a frame with an impossible length closes its connection, the unsent answers before it included, and no other
  c7 without --data-dir: in memory, no space UUID, no copy on disk to report

Usage: test_server_cli.py BUILD_DIR
"""
import os
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_fail_closed as fc  # noqa: E402
import test_startup_errors as se  # noqa: E402
import witness_state  # noqa: E402
from ports import free_ports  # noqa: E402

BUILD = sys.argv[1] if len(sys.argv) > 1 else "build"
HEALTH = "role=n term=0 uuid={uuid} epoch=1 leases="
STATUS = {"role": "n", "term": "0", "shards": "1", "live": "0", "degraded": "0", "blocked": "0", "epoch": "1",
          "unproven": "0", "proven": "0", "min_copies": "1", "achievable": "local", "reduced": "0"}


class Node:
    def __init__(self, args, last="space uuid ", cwd=None):
        self.p = subprocess.Popen([os.path.abspath(se.SERVER), *args], stdout=subprocess.PIPE, text=True, cwd=cwd)
        self.out = ""
        for line in self.p.stdout:
            self.out += line
            if line.startswith(last):
                self.uuid = line.split()[2]
                return
        raise AssertionError(f"{args}: exited {self.p.wait()}\n{self.out}")

    def stop(self, sig):
        self.p.send_signal(sig)
        assert self.p.wait(30) == 0, (sig, self.p.returncode)

    def kill(self):
        self.p.kill()
        self.p.wait()


def c1(work, lease):
    d = f"{work}/refused"
    base = ["--shards", "1", "--data-dir", d]
    for args, why in [
            (["--bogus"], "unknown flag --bogus"), (["--port"], "missing value for --port"),
            (["--shards", "257"], "--shards takes 1 to 256"), (["--shards", "-1"], "--shards takes 1 to 256"),
            (["--sb-placement", "x"], "--sb-placement takes unchecked"),
            (["--space-uuid", "4e"], "--space-uuid takes 32 hex digits, not all zero"),
            (["--space-uuid", "0" * 32], "--space-uuid takes 32 hex digits, not all zero"),
            (["--space-uuid", "+1" * 16], "--space-uuid takes 32 hex digits, not all zero"),
            (["--host", "localhost"], "snc_server: --host localhost is not an IPv4 address"),
            (["--host", "0.0.0.0"], "snc_server: binding 0.0.0.0 needs --tls-dir"),
            (["--leases", "192.0.2.77:1"], "snc_server: 192.0.2.77:1: not loopback, and without --tls-dir"),
            (["--leases", "127.0.0.1:1,192.0.2.77:1"], "snc_server: 192.0.2.77:1: not loopback, and without --tls-dir"),
            (["--leases", "no.such.host.invalid:1"], "does not resolve to an IPv4 address")] + [
            (["--leases", x], "--leases takes [NAME@]HOST:PORT[,...]")
            for x in ("", ",", ":1", "h", "h:0", "h:65536", "h:+1", "h:1,", "B@h:1")] + [
            (["--lease-authority", x], "--lease-authority takes the authority's ID (hex)")
            for x in ("", "0", "xyz", "+1", "1" * 17)]:
        se.refused(base + lease + args, why)
        assert not os.path.exists(d), args
    for some in ([], lease[:2], lease[2:]):
        se.refused(base + some, "needs a lease authority")
        assert not os.path.exists(d), some
    os.makedirs(f"{work}/node/sub")
    os.symlink(f"{work}/node/sub", f"{work}/link")
    open(f"{work}/file", "w").close()
    for audit, why in [("node", "is the data directory"), ("node/sub", "is the data directory"),
                       ("link", "or inside it: AUDIT NAME could replace the node's own files"),
                       ("none", "No such file or directory"), ("file", "Not a directory")]:
        se.refused(["--shards", "1", "--data-dir", f"{work}/node", "--audit-dir", f"{work}/{audit}", *lease], why)
    assert os.listdir(f"{work}/node") == ["sub"]


def ask_raw(admin, data, host="127.0.0.1"):
    """What the admin port answers `data` with, up to its close, and the time that took."""
    t = time.time()
    with socket.create_connection((host, admin), 10) as s:
        s.sendall(data)
        got = b""
        try:
            while chunk := s.recv(65536):
                got += chunk
        except ConnectionResetError:  # closed with bytes unread
            pass
        return got, time.time() - t


def reachable(host, port):
    try:
        socket.create_connection((host, port), 1).close()
        return True
    except OSError:
        return False


def main():
    work = tempfile.mkdtemp(prefix="snc-cli-")
    auth = witness_state.Authority(BUILD, work)
    node = None
    try:
        c1(work, auth.args)
        print("c1 refused command lines: exit 2, nothing written")

        (port,), (admin,), (port2,) = free_ports(1, 2), free_ports(1), free_ports(1)
        d = f"{work}/d"
        args = ["--shards", "1", "--objects", "1000", "--data-dir", d, "--port", str(port), "--admin-port", str(admin),
                *auth.args]
        se.refused(args + ["--space-uuid", "4e" * 16], "never supplied (N1)", code=1)
        assert not os.path.exists(d) or not os.listdir(d), os.listdir(d)

        node = Node(args)
        uuid = node.uuid
        assert re.search(rf"^snc_server shards=1 ports {port}-{port} durability=DURABLE .* mint_local=1$", node.out,
                         re.M), node.out
        fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port")
        h = fc.ask(admin, "HEALTH")
        assert h.startswith(HEALTH.format(uuid=uuid)) and " shards=1" in h, h
        st = dict(x.split("=", 1) for x in fc.ask(admin, "STATUS").split())
        assert st["uuid"] == uuid and {k: st[k] for k in STATUS} == STATUS, st
        for line, want in [("PING", "NO unknown request"), ("health", "NO unknown request"), ("", "NO unknown request"),
                           ("HEALTH ", "NO unknown request"), ("DEBUG STALL 0 1", "NO unknown request"),
                           ("MOVE INFO 0", "NO unknown request"), ("PROMOTE", "NO not a standby"),
                           ("PROMOTE FORCE 1", "NO not a standby")]:
            assert ask_raw(admin, line.encode() + b"\n")[0].decode() == want + "\n", line
        acct = fc.create_here(port)

        assert se.run(args + ["--port", str(port2), "--admin-port", "0"], want_line=False)[0] == 1  # directory in use
        assert se.run(args + ["--port", str(port2), "--data-dir", f"{work}/other"], want_line=False)[0] == 1
        print("c4 a directory or an admin port in use: exit 1")

        got, took = ask_raw(admin, b"HEALT")
        assert got == b"" and 0.4 < took < 3, (got, took)
        assert ask_raw(admin, b"x" * ((64 << 10) + 1))[0] == b"NO line too long\n"
        assert ask_raw(admin, b"STATUS\nHEALTH\n")[0].count(b"\n") == 1
        idle = [socket.create_connection(("127.0.0.1", admin), 10) for _ in range(300)]
        t = time.time()
        assert fc.ask(admin, "HEALTH").startswith("role=n ") and time.time() - t < 1
        for s in idle:
            s.close()
        print("c5 admin port: half a line, a long line, bytes after the line, 300 silent connections")

        good = struct.pack("<IBBHIIQ16sQ", 48, 1, 0, 0, 1, 0, 1, bytes(16), 0)  # no such object: answered at once
        with socket.create_connection(("127.0.0.1", port), 10) as other:
            for size in (0, 47, 48 + (64 << 10) + 1, 0xffffffff):
                with socket.create_connection(("127.0.0.1", port), 10) as c:
                    c.sendall(good)
                    assert len(c.recv(48, socket.MSG_WAITALL)) == 48
                    c.sendall(good * 3 + struct.pack("<I", size))
                    got = c.recv(4096)
                    assert got == b"", (size, len(got))
            other.sendall(good)
            assert len(other.recv(48, socket.MSG_WAITALL)) == 48
        print("c6 a frame with an impossible length: closed without the answers before it")

        node.stop(signal.SIGINT)
        node = Node(args + ["--space-uuid", uuid])
        assert node.uuid == uuid and fc.balance(port, acct) == (fc.OK, 1000000)
        fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port after the restart")
        node.p.send_signal(signal.SIGUSR1)  # a standby's promotion, nothing to a primary
        time.sleep(0.2)
        assert fc.ask(admin, "HEALTH").startswith("role=n ")
        node.stop(signal.SIGTERM)

        # A bare relative directory, and both listeners on --host alone.
        os.mkdir(f"{work}/cwd")
        node = Node([*args, "--data-dir", "rel", "--host", "127.0.0.2", "--no-mint-local"], cwd=f"{work}/cwd")
        assert os.path.isdir(f"{work}/cwd/rel/wal") and "mint_local=0" in node.out, node.out
        fc.wait(lambda: reachable("127.0.0.2", admin), "admin port on 127.0.0.2")
        assert ask_raw(admin, b"HEALTH\n", "127.0.0.2")[0].startswith(b"role=n ")
        assert reachable("127.0.0.2", port)
        assert not reachable("127.0.0.1", port) and not reachable("127.0.0.1", admin)
        node.stop(signal.SIGTERM)
        print("c2, c3 startup, HEALTH, STATUS, refused verbs, restart, exit 0 on SIGINT and SIGTERM")

        node = Node(["--shards", "2", "--space-uuid", "4e" * 16, "--port", str(port), "--admin-port", str(admin),
                     *auth.args], last="snc_server shards=")
        assert re.search(rf"^snc_server shards=2 ports {port}-{port + 1} durability=none \(in memory\) mint_local=1$",
                         node.out, re.M), node.out
        fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port")
        st = dict(x.split("=", 1) for x in fc.ask(admin, "STATUS").split())
        want = STATUS | {"uuid": "0" * 32, "shards": "2", "min_copies": "0", "achievable": "none"}
        assert {k: st[k] for k in want} == want, st
        node.stop(signal.SIGTERM)
        print("c7 in memory")
        print("test_server_cli: ok")
    finally:
        if node:
            node.kill()
        auth.stop()
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
