#!/usr/bin/env python3
"""The command line, admin port and stop of one durable shard, the same on snc_server and snc_rs_server
(run_on_engine.py starts it on either).

  c1 refused at parse or before the engine starts: exit 2 with the reason, nothing written
  c2 --space-uuid on a new directory: exit 1, nothing written (N1); on an existing one: starts
  c3 a node starts, prints its startup and space lines, answers HEALTH and STATUS, and refuses what it is not;
     SIGINT and SIGTERM end it with status 0; its space and an acknowledged object outlive a restart
  c3 also: a bare relative --data-dir, both ports on --host alone, SIGUSR1 ignored
  c4 a second node on the same directory, or on an admin port in use, exits 1; on a client port in use it
     makes nothing
  c5 the admin port: no answer to half a line, which is closed after 500 ms; a line over 64 KiB is refused; bytes
     after the line are ignored; HEALTH answers while 300 connections send nothing
  c6 a frame with an impossible length closes its connection, the unsent answers before it included, and no other; the
     requests before it take effect
  c7 without --data-dir: in memory, no space UUID, no copy on disk to report; without --port: port 7400
  c8 kept admin connections: one numbered request after another; what is not one request closes it; the least recently
     used idle one makes room, more than twice that many are refused, a silent one closes after 30 s; --no-keep
  c9 a damaged directory: the same reason and exit status, and the refused start changes no file but, on snc_server, the
     superblock, whose fresh lease block it records before it reads the log
  c10 a lease block that must not be used (not the named authority's, no identity, one used before) or a
     directory whose leases came from none: refused; members of a group asked in turn
  c11 a call the system refuses, at the start or on a live connection: the reason, and the server ends;
      small answers are sent at once (TCP_NODELAY); a file system without a placement check: only with
      --sb-placement unchecked
  c12 a stop with records not yet flushed: requests that arrived are answered, and a restart has every one answered;
      the running admin request is answered, those behind it are refused
  c13 limits as they act: 16 admin requests wait behind the running one, 2,048 requests on their way to a stalled shard,
      one flush for requests sent together, and an idle shard that soon sleeps
  c14 a refused create leaves nothing; a write completes though its client has gone; --cpus pins each shard to its own;
      two spaces have two UUIDs; an authority that does not answer is asked for 5 s
  c15 limits as they act: a log segment of 64 MiB, no more requests from a client that leaves 1 MiB of answers unread,
      131,072 requests of a shard that wait for others
  c16 admin limits as they act: 64 answers on their way, each for 5 s, 64 idle kept connections; the trace lines of what
      timed out; RESOURCES while requests wait
  c17 what the admin port counts: answers under way, broken off and not accepted; memory; records in the log and those a
      start would read again; what each step of a transfer logs. AUDIT NAME: its file is the old or the new one, whole
  c18 a client session not used for an hour goes at the next checkpoint, no earlier

Usage: test_server_cli.py BUILD_DIR
"""
import collections
import concurrent.futures
import contextlib
import fcntl
import os
import re
import resource
import select
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_fail_closed as fc  # noqa: E402
import test_retry_refund as rr  # noqa: E402
import test_startup_errors as se  # noqa: E402
import witness_state  # noqa: E402
from ports import free_ports  # noqa: E402

BUILD = sys.argv[1] if len(sys.argv) > 1 else "build"
HEALTH = "role=n term=0 uuid={uuid} epoch=1 leases="
STATUS = {"role": "n", "term": "0", "shards": "1", "live": "0", "degraded": "0", "blocked": "0", "epoch": "1",
          "unproven": "0", "proven": "0", "min_copies": "1", "achievable": "local", "reduced": "0"}


class Node:
    def __init__(self, args, last="space uuid ", **popen):
        self.p = subprocess.Popen([os.path.abspath(se.SERVER), *args], stdout=subprocess.PIPE, text=True, **popen)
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
            (["--debug-barrier", "x"], "--debug-barrier takes hold:MS or crash"),
            (["--debug-barrier", "crash"], "--debug-barrier is for tests: it needs --debug-admin"),
            (["--space-uuid", "4e"], "--space-uuid takes 32 hex digits, not all zero"),
            (["--space-uuid", "0" * 32], "--space-uuid takes 32 hex digits, not all zero"),
            (["--space-uuid", "+1" * 16], "--space-uuid takes 32 hex digits, not all zero"),
            (["--host", "localhost"], "snc_server: --host localhost is not an IPv4 address (0.0.0.0 is every interface)"),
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
    # A standby without a directory, before it wants its port or a lease; a server in memory that is none still starts.
    port, link = free_ports(2)
    with socket.create_server(("127.0.0.1", port)):
        for none in ([], ["--data-dir", ""]):
            se.refused(["--shards", "1", "--port", str(port), "--standby", str(link), *none, *lease],
                       "snc_server: --standby needs --data-dir: in memory it would take nothing from a primary, and serve")
        # Nor a primary whose standby it could not have.
        for none in ([], ["--data-dir", ""]):
            for alone in (["--replica-timeout-ms", "0"], ["--accept-acked-write-loss"]):
                se.refused(["--shards", "1", "--port", str(port), "--replica-of", f"127.0.0.1:{link}", *alone, *none, *lease],
                           "snc_server: --replica-of needs --data-dir: in memory it would serve without its standby")
        for nowhere in (f":{link}", f"n@:{link}", "127.0.0.1", ""):
            se.refused(["--shards", "1", "--port", str(port), "--replica-of", nowhere, "--replica-timeout-ms", "0",
                        "--data-dir", d, *lease], "--replica-of takes [NAME@]HOST:PORT")
            assert not os.path.exists(d), nowhere
    n = Node(["--shards", "1", "--port", str(port), *lease], last="ckpt_pacing")
    assert fc.request(port, 1, fc.OP_GET_BALANCE, bytes(16))[0] == fc.E_NOT_FOUND
    n.kill()
    se.refused(["--data-dir", d, "--cpus", ",".join(["0"] * 257), *lease],
               "snc_server: 257 CPUs would give 257 shards; at most 256, so pass --shards")
    os.makedirs(f"{work}/node/sub")
    os.symlink(f"{work}/node/sub", f"{work}/link")
    open(f"{work}/file", "w").close()
    inside = f" is the data directory {work}/node or inside it: AUDIT NAME could replace the node's own files\n"
    for audit, why in [("node", inside), ("node/sub", inside), ("link", inside),
                       ("none", ": No such file or directory\n"), ("file", ": Not a directory\n")]:
        se.refused(["--shards", "1", "--data-dir", f"{work}/node", "--audit-dir", f"{work}/{audit}", *lease],
                   f"snc_server: --audit-dir {work}/{audit}{why}")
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


class Kept:
    def __init__(self, admin, first=b"KEEP 1\n"):
        self.s = socket.create_connection(("127.0.0.1", admin), 10)
        self.s.sendall(first)
        self.hello = self.line()

    def line(self):
        """The next line, or b"" once closed."""
        got = b""
        try:
            while not got.endswith(b"\n") and (c := self.s.recv(1)):
                got += c
        except ConnectionResetError:  # closed with bytes unread
            pass
        return got

    def ask(self, line):
        self.s.sendall(line + b"\n")
        return self.line()


def c8(args, admin):
    limits = lambda: resource.setrlimit(resource.RLIMIT_NOFILE, (160, 160))  # noqa: E731
    node = Node(args, last="snc_server shards=", preexec_fn=limits)  # so 160 / 16 idle connections are kept
    try:
        fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port")
        count = lambda: {k[4:]: int(v) for k, v in (x.split("=", 1) for x in fc.ask(admin, "HEALTH").split())  # noqa: E731
                         if k.startswith("adm_ke") or k == "adm_timeouts"}
        silent = Kept(admin)
        assert silent.hello == b"OK keep\n", silent.hello
        k = Kept(admin)
        for seq, line, want in [(b"1", b"HEALTH", b"1 role=n "), (b"7", b"STATUS", b"7 role=n "),
                                (b"007", b"NOPE", b"007 NO unknown request\n"), (b"0", b"", b"0 NO unknown request\n"),
                                (b"9" * 20, b"KEEP 1", b"9" * 20 + b" NO unknown request\n")]:
            got = k.ask(b"K " + seq + b" " + line)
            assert got.startswith(want) and got.endswith(b"\n"), (line, got)
        k.s.sendall(b"K 1")
        time.sleep(0.2)
        assert k.ask(b"2 PROMOTE") == b"12 NO not a standby\n"
        assert count() == {"timeouts": 0, "kept": 2, "keep_ok": 2, "keep_full": 0, "kept_idle_closed": 0,
                           "kept_evicted": 0, "kept_proto": 0}, count()
        for wrong in [b"HEALTH\n", b"KK 1 HEALTH\n", b"K  HEALTH\n", b"K x HEALTH\n", b"K 1x HEALTH\n",
                      b"K " + b"1" * 21, b"K -1 HEALTH\n", b"K 1 HEALTH\nK 2 HEALTH\n", b"K 1 " + b"x" * (65 << 10)]:
            k = Kept(admin)
            k.s.sendall(wrong)
            assert k.line() == b"", wrong
        assert Kept(admin, b"KEEP 1\nK 1 HEALTH\n").hello == b""
        assert Kept(admin, b"KEEP 2\n").hello == b"NO unknown request\n"
        k = Kept(admin)
        assert fc.ask(admin, "DEBUG STALL 0 300") == "OK"
        k.s.sendall(b"K 1 STATUS\n")  # waits for the shard
        time.sleep(0.05)
        assert k.ask(b"K 2 HEALTH") == b""
        k = Kept(admin)
        k.s.sendall(b"K 1 HEAL")
        t = time.time()
        assert k.line() == b"" and 0.4 < time.time() - t < 3
        got = count()
        assert (got["kept"], got["kept_proto"], got["timeouts"]) == (1, 11, 1), got

        idle = [Kept(admin) for _ in range(9)]
        assert silent.ask(b"K 1 HEALTH").startswith(b"1 role=n ")  # now the most recently used
        time.sleep(0.05)
        idle.append(Kept(admin))
        assert idle[0].line() == b"" and count()["kept"] == 10 and count()["kept_evicted"] == 1
        del idle[0]
        for k in idle:
            k.s.sendall(b"K 1 ")
        time.sleep(0.05)
        more = [Kept(admin) for _ in range(9)]
        more[0].s.sendall(b"K 1 ")
        time.sleep(0.05)
        more.append(Kept(admin))
        assert all(k.hello == b"OK keep\n" for k in more), [k.hello for k in more]
        full = Kept(admin)
        assert full.hello == b"NO keep full\n" and count()["keep_full"] == 1, (full.hello, count())
        for k in idle + more[:1]:
            assert k.ask(b"HEALTH").startswith(b"1 role=n ")
        for k in [silent, *idle, *more, full]:
            k.s.close()
        silent, t = Kept(admin), time.time()
        silent.s.settimeout(40)
        assert silent.line() == b"" and 29 < time.time() - t < 33, time.time() - t
        assert count()["kept_idle_closed"] == 1, count()
        node.stop(signal.SIGTERM)

        node = Node(args + ["--no-keep"], last="snc_server shards=")
        fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port")
        assert Kept(admin).hello == b"NO unknown request\n" and count()["keep_ok"] == 0
        node.stop(signal.SIGTERM)
    finally:
        node.kill()


def overwrite(path, at, data):
    with open(path, "r+b") as f:
        f.seek(at)
        f.write(data)


def c9(work, args, port):
    base = f"{work}/base"
    for _ in range(3):
        node = Node([*args, "--data-dir", base])
        for _ in range(5):
            fc.create_here(port)
        node.kill()
    stream = "wal/s000"
    first, middle, last = sorted(n for n in os.listdir(f"{base}/{stream}") if n.endswith(".wal"))
    first, middle, last = (f"{stream}/{n}" for n in (first, middle, last))
    d = f"{work}/damaged"
    at = lambda name: f"{d}/{name}"  # noqa: E731

    def zero_superblocks():
        for c in "ab":
            overwrite(at(f"superblock.{c}"), 0, bytes(os.path.getsize(at(f"superblock.{c}"))))

    def set_term(term):
        for path in at("superblock.a"), at("superblock.b"):
            for slot in 0, fc.SB_SPACING:
                with open(path, "rb") as f:
                    f.seek(slot)
                    b = bytearray(f.read(fc.SB_SLOT))
                b[56:64] = struct.pack("<Q", term)
                b[12:16] = bytes(4)
                b[12:16] = struct.pack("<I", fc.crc32c(b))
                overwrite(path, slot, b)

    def link(name):
        os.rename(at(name), at("elsewhere"))
        os.symlink(at("elsewhere"), at(name))

    def as_dir(name):
        os.unlink(at(name))
        os.mkdir(at(name))

    refusal, fatal = "snc_server: not started: ", "snc storage: "
    unfenced = (f"{refusal}this data directory was last written by a binary without I/O fencing (AFR-R-49): start it once "
                "with --io-fence-adopt, only after the machine's kernel has rebooted since that binary last ran "
                "(docs/AFR_R49_FIX_DESIGN.md, Rule Q)")

    def stops(want, *flags):
        got = subprocess.run([se.SERVER, *args, "--data-dir", d, *flags], stdout=subprocess.DEVNULL,
                             stderr=subprocess.PIPE, text=True, timeout=30)
        assert got.returncode == (1 if want.startswith(refusal) else -signal.SIGABRT), (want, got)
        assert got.stderr.splitlines()[-1].startswith(want), (want, got)

    for damage, want in [
            (lambda: os.unlink(at("superblock.a")), f"{refusal}superblock file {d}/superblock.a is missing or has the "
                                                    "wrong size"),
            (lambda: os.truncate(at("superblock.b"), 4096), f"{refusal}superblock file {d}/superblock.b is missing or "
                                                            "has the wrong size"),
            (lambda: as_dir("superblock.a"), f"{refusal}cannot read superblock copy {d}/superblock.a: Is a directory"),
            (zero_superblocks, f"{refusal}no valid SNC superblock in {d} (data present: refusing to initialize, spec "
                               "C13)"),
            (lambda: set_term(2**64 - 1), f"{refusal}the superblock's term is not a valid one"),
            (lambda: os.unlink(at("io_fence")), unfenced),
            (lambda: (zero_superblocks(), os.unlink(at("io_fence"))), unfenced),
            (lambda: overwrite(at("io_fence"), 3, b"\xff"), f"{fatal}damaged {d}/io_fence"),
            (lambda: as_dir("io_fence"), f"{fatal}damaged {d}/io_fence"),
            (lambda: overwrite(at("role"), 0, b"standby\n"), f"{refusal}this data directory may hold a standby's "
                                                             "records"),
            (lambda: os.unlink(at("role")), f"{refusal}this data directory may hold a standby's records"),
            (lambda: as_dir("role"), f"{refusal}this data directory may hold a standby's records"),
            (lambda: os.mkdir(at("wal/s256")), f"{fatal}unknown entry in WAL directory: s256"),
            (lambda: os.mkdir(at("wal/x")), f"{fatal}unknown entry in WAL directory: x"),
            # Two at once: which one is named.
            (lambda: (set_term(2**64 - 1), os.mkdir(at("wal/x"))), f"{refusal}the superblock's term is not a valid one"),
            (lambda: (zero_superblocks(), os.mkdir(at("wal/x"))), f"{fatal}unknown entry in WAL directory: x"),
            (lambda: (os.unlink(at("role")), os.mkdir(at("wal/x"))), f"{fatal}unknown entry in WAL directory: x"),
            (lambda: (shutil.rmtree(at("wal")), open(at("wal"), "w").close()), f"{fatal}not a directory: {d}/wal"),
            (lambda: open(at("wal/x"), "w").close(), f"{fatal}not a directory: {d}/wal/x"),
            (lambda: os.rename(at(first), at("wal/s000/x")), f"{fatal}unknown entry in WAL stream directory "
                                                             f"{d}/wal/s000: x"),
            (lambda: as_dir(middle), f"{fatal}not a regular file: {d}/{middle}"),
            (lambda: link(middle), f"{fatal}not a regular file or directory: {d}/{middle}"),
            (lambda: os.unlink(at(first)), f"{fatal}WAL missing records before {d}/{middle}"),
            (lambda: os.unlink(at(middle)), f"{fatal}WAL gap before segment (spec C4): {d}/{last}"),
            (lambda: overwrite(at(last), 2, b"\xff"), f"{fatal}bad WAL segment header: {d}/{last}"),
            (lambda: os.truncate(at(middle), 0), f"{fatal}bad WAL segment header: {d}/{middle}"),
            (lambda: overwrite(at(last), 4096 + 200, b"\xff"), f"{fatal}acknowledged WAL records missing from LSN 11 "
                                                               f"(frame for LSN 12 at offset 8192): {d}/{last}")]:
        shutil.copytree(base, d)
        damage()
        others = lambda: [f for f in se.listing(d) if not f[0].startswith("superblock.")]  # noqa: E731
        before = others()
        stops(want)
        assert others() == before, want
        shutil.rmtree(d)
    shutil.copytree(base, d)
    set_term(2**64 - 2)
    link("role")
    (admin,) = free_ports(1)
    node = Node([*args, "--data-dir", d, "--admin-port", str(admin)])
    fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port")
    said = [fc.ask(admin, verb) for verb in ("HEALTH", "STATUS")]
    node.stop(signal.SIGTERM)
    assert all(x.startswith(f"role=n term={2**64 - 2} ") for x in said), said
    os.unlink(at("elsewhere"))
    shutil.rmtree(d)
    shutil.copytree(base, d)
    os.unlink(at("io_fence"))
    log = f"{work}/adopt.log"
    with open(log, "w") as f:
        Node([*args, "--data-dir", d, "--io-fence-adopt"], stderr=f).stop(signal.SIGTERM)
    assert f"snc: --io-fence-adopt: operator confirmed a kernel reboot since the last unfenced writer of {d}\n" in (
        open(log).read())
    Node([*args, "--data-dir", d]).stop(signal.SIGTERM)
    overwrite(at("io_fence"), 3, b"\xff")  # the flag adopts a missing record, not a damaged one
    stops(f"{fatal}damaged {d}/io_fence", "--io-fence-adopt")
    shutil.rmtree(d)
    os.makedirs(d)
    open(at("io_fence"), "w").close()
    stops(f"{fatal}damaged {d}/io_fence")
    assert os.listdir(d) == ["io_fence"]
    shutil.rmtree(d)
    shutil.copytree(base, d)
    with open(at(last), "rb") as held:  # an earlier process's write still under way
        fcntl.flock(held, fcntl.LOCK_EX)
        good = held.read(4096)
        overwrite(at(last), 0, bytes([0xff]) * 4096)
        p = subprocess.Popen([os.path.abspath(se.SERVER), *args, "--data-dir", d], stdout=subprocess.PIPE, text=True)
        try:
            time.sleep(1)
            assert p.poll() is None  # the log is not judged yet
            overwrite(at(last), 0, good)
            fcntl.flock(held, fcntl.LOCK_UN)
            assert any(x.startswith("space uuid ") for x in p.stdout)
            p.send_signal(signal.SIGTERM)
            assert p.wait(30) == 0
        finally:
            p.kill()
            p.wait()
    shutil.rmtree(d)
    os.makedirs(f"{d}/lost+found")  # the root of a new file system
    Node([*args, "--data-dir", d]).stop(signal.SIGTERM)
    for size in 0, 1 << 20:  # a crash while the newest segment was created
        shutil.rmtree(d)
        shutil.copytree(base, d)
        os.truncate(at(last), 0)
        os.truncate(at(last), size)
        Node([*args, "--data-dir", d]).stop(signal.SIGTERM)


def c10(work, args, port):
    said, asked = [], []
    lone, no = (socket.create_server(("127.0.0.1", 0)) for _ in range(2))

    def authority(member, said):
        while True:
            try:
                c, _ = member.accept()
            except OSError:
                return
            with c:
                assert c.recv(100) == b"LEASES TAKE 65536\n"
                asked.append(member)
                c.sendall((said.pop(0) if len(said) > 1 else said[0]).encode())

    threading.Thread(target=authority, args=(lone, said), daemon=True).start()
    threading.Thread(target=authority, args=(no, ["NO\n"]), daemon=True).start()
    d = f"{work}/leases"
    args = [*args, "--data-dir", d, "--leases", f"127.0.0.1:{lone.getsockname()[1]}", "--lease-authority"]
    block = lambda n, by="abc": f"BLOCK {(1 << 32) + (n << 16)} {(1 << 32) + (n + 1 << 16)} {by}\n"  # noqa: E731

    def start(*answers, named="abc"):
        said[:] = answers
        return Node([*args, named])

    def refused(answer, why, named="abc"):
        said[:] = [answer]
        se.refused([*args, named], f"snc_server: not started: {why}", code=1)

    # Too short: asks again. Shorter than asked for, but enough: takes it.
    start("BLOCK 4294967296 4294967296 abc\n", "BLOCK 4295032832 4295032840 abc\n").kill()
    old = {n: open(f"{d}/superblock.{n}", "rb").read() for n in "ab"}
    node = start(block(2))
    fc.create_here(port)
    node.kill()
    for lo in 5, (1 << 32) - 1:
        refused(f"BLOCK {lo} {lo + 65536} abc\n", "no mint lease block from the lease authority")
    refused(block(3).replace(" abc", " 0"), "the lease authority has no identity")
    refused(block(3, "def"), "the lease authority is not the one this cluster names")
    refused(block(3, "def"), "the lease authority is not the one this directory took blocks from", named="def")
    refused(block(2), "the lease authority gave a block below one this directory used")
    for n, sb in old.items():
        overwrite(f"{d}/superblock.{n}", 0, sb)
    refused(block(2), "an ID in this directory is in the fresh lease block")
    start(block(3)).kill()
    for leases, why in [((9, 0, 0, 0), "this data directory minted IDs from its own counter (no lease blocks), so it "
                                       "never joins a lease authority, a replicated pair or a cluster (AD-1): start a "
                                       "new directory with lease blocks"),
                        ((1 << 33, 1 << 32, 1 << 33, 0), "this data directory has no lease authority on record but held "
                                                         "a lease block (N2): it never adopts one; reseed it from a "
                                                         "verified peer")]:
        for path in (f"{d}/superblock.{n}" for n in "ab"):
            whole = bytearray(open(path, "rb").read())
            for slot in (0, len(whole) // 2):
                sb = whole[slot:slot + 8192]
                assert sb[:8] == b"SNCSUPR1"
                sb[12:16] = bytes(4)
                sb[40:48], sb[64:88] = struct.pack("<Q", leases[0]), struct.pack("<3Q", *leases[1:])
                sb[12:16] = struct.pack("<I", fc.crc32c(bytes(sb)))
                overwrite(path, slot, sb)
        refused(block(4), why)
    os.unlink(f"{d}/role")  # judged before N2
    refused(block(4), "this data directory may hold a standby's records and never verified its lease authority with a "
                      "primary: it does not start as a primary")
    # One ID for two shards: asks again.
    said[:] = ["BLOCK 4295032832 4295032833 abc\n", "BLOCK 4295032832 4295032834 abc\n"]
    Node([*args, "abc", "--shards", "2", "--data-dir", f"{work}/two"]).kill()
    assert len(said) == 1
    # A group: the members are tried in turn, past one that is gone and one that says NO.
    with socket.socket() as gone:
        gone.bind(("127.0.0.1", 0))
        said[:], asked[:] = [block(2)], []
        group = ",".join(f"127.0.0.1:{s.getsockname()[1]}" for s in (gone, no, lone))
        Node([*args, "abc", "--data-dir", f"{work}/group", "--leases", group]).kill()
        assert asked == [no, lone]
    lone.close()
    no.close()


def c11(work, lease, port):
    lib = f"{work}/fail_calls.so"
    src = os.path.join(os.path.dirname(os.path.abspath(__file__)), "fail_calls.cpp")
    subprocess.run(["c++", "-std=c++20", "-shared", "-fPIC", "-o", lib, src, "-ldl"], check=True)
    memory = ["--shards", "1", "--port", str(port), "--admin-port", "0", *lease]
    topology = struct.pack("<IBBHIIQ16sQ", 48, 4, 0, 0, 0, 0, 1, bytes(16), 0)

    log = f"{work}/nodelay.log"
    with open(log, "w") as f:
        node = Node(memory, last="snc_server shards=", stderr=f,
                    env=os.environ | {"LD_PRELOAD": lib, "FAIL": "nodelay"})
    asked = lambda: open(log).read().count("TCP_NODELAY 1\n")  # noqa: E731  # also when asking for leases
    try:
        before = asked()
        with socket.create_connection(("127.0.0.1", port), 10) as c:
            c.sendall(topology)
            assert c.recv(48) and asked() == before + 1 and "TCP_NODELAY 0" not in open(log).read()
        node.stop(signal.SIGTERM)
    finally:
        node.kill()
    rust = "snc_rs_server: " in open(log).read()

    # snc_server aborts, against D4 (docs/RUST_BUILD_PLAN.md 5).
    def ended(fail, said, load=None, status=1 if rust else -signal.SIGABRT, args=memory):
        log = f"{work}/{fail}.log"
        with open(log, "w") as f:
            p = subprocess.Popen([os.path.abspath(se.SERVER), *args], stdout=f, stderr=f,
                                 env=os.environ | {"LD_PRELOAD": lib, "FAIL": fail})
        try:
            if load:
                fc.wait(lambda: "snc_server shards=" in open(log).read(), "a start")
                load()
            assert p.wait(30) == status, (fail, p.returncode)
        finally:
            p.kill()
            p.wait()
        got = open(log).read()
        assert re.search(said, got, re.M), (fail, got)

    def ask():
        with socket.create_connection(("127.0.0.1", port), 10) as c:
            try:
                c.sendall(topology)
                assert c.recv(48) == b""
            except ConnectionError:
                pass

    def ask_and_not_read():
        with socket.create_connection(("127.0.0.1", port), 10) as c:
            try:
                c.sendall(topology * 200000)
            except OSError:
                return
            raise AssertionError("a client that reads nothing was never held back")

    ended("socket:1", "^socket: Too many open files$")
    if rust:  # std's own listen, which it does not tell from the bind
        ended("listen:1", f"^bind 127.0.0.1:{port}: Address already in use$")
    ended(f"listen:{1 + rust}", "^listen: Address already in use$")
    (admin,) = free_ports(1)
    for n in (3, 4) if rust else (2,):
        ended(f"listen:{n}", f"^cannot listen on admin port 127.0.0.1:{admin}: Address already in use$", status=1,
              args=[*memory, "--admin-port", str(admin)])
    ended("epoll_create1:1", "^epoll_create1: Too many open files$")
    ended("add:1", "^epoll_ctl: No space left on device$")
    # The listener, then in snc_rs_server the waker, then the client.
    ended(f"add:{2 + rust}", "^epoll_ctl: No space left on device$", ask)
    ended("mod:1", "(?s)epoll_ctl: .*Cannot allocate memory", ask_and_not_read, status=-signal.SIGABRT)

    env = os.environ | {"LD_PRELOAD": lib, "FAIL": "statfs:1"}
    d = [*memory, "--data-dir", f"{work}/btrfs"]
    got = subprocess.run([se.SERVER, *d], env=env, capture_output=True, text=True, timeout=30)
    assert got.returncode == 1 and "cannot be checked (file system type 0x9123683e is" in got.stderr, got
    with open(f"{work}/unchecked.log", "w") as f:
        node = Node([*d, "--sb-placement", "unchecked"], env=env, stderr=f)
    node.stop(signal.SIGTERM)
    assert "placement UNCHECKED (file system type 0x9123683e" in open(f"{work}/unchecked.log").read()


def reachable(host, port):
    try:
        socket.create_connection((host, port), 1).close()
        return True
    except OSError:
        return False


def c12(work, lease):
    base = free_ports(4)[0]
    args = ["--shards", "4", "--port", str(base), "--data-dir", f"{work}/stop", *lease]
    node = Node(args)
    ids = [fc.create_here(base + s) for s in range(4)]
    node.stop(signal.SIGTERM)
    applied, sent = 2, 50
    slow = {"LD_PRELOAD": f"{work}/fail_calls.so", "FAIL": "slowwrite"}

    def deposit(s, flags):
        return struct.pack("<IBBHIIQ16sQ", 64, 1, flags, 0, fc.OP_DEPOSIT, 0, s, fc.oid_bytes(ids[s]), 0) + \
            struct.pack("<qQ", 1, 1)

    before = [1000000] * 4
    try:
        for last in (range(4), range(1), ()):  # requests of these shards, still unanswered at the stop
            node = Node([*args, "--group-commit-us", "400000"], env=os.environ | slow)
            with socket.create_connection(("127.0.0.1", base), 10) as c, c.makefile("rb") as answers:
                def answer():
                    head = answers.read(48)
                    assert len(head) == 48, "closed without an answer"
                    length, _, _, status = struct.unpack_from("<IBBH", head)
                    assert status == fc.OK and len(answers.read(length - 48)) == length - 48, status

                c.sendall(b"".join(deposit(s, applied) for s in range(4)) * sent)
                for _ in range(4 * sent):
                    answer()
                c.sendall(b"".join(deposit(s, 0) for s in last))
                time.sleep(0.05)
                node.p.send_signal(signal.SIGTERM)
                for _ in last:
                    answer()
                assert node.p.wait(30) == 0, node.p.returncode
            node = Node(args)
            after = [fc.balance(base, i)[1] for i in ids]
            assert [a - b for a, b in zip(after, before)] == [sent + (s in last) for s in range(4)], (before, after)
            before = after
            node.stop(signal.SIGTERM)

        many = 1000  # more than one read of the connection
        (admin,) = free_ports(1)
        node = Node([*args, "--admin-port", str(admin), "--debug-admin"])
        fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port")
        kept, idle = Kept(admin), Kept(admin)
        with socket.create_connection(("127.0.0.1", base), 10) as c, \
                socket.create_connection(("127.0.0.1", admin), 10) as running, \
                socket.create_connection(("127.0.0.1", admin), 10) as queued:
            assert fc.ask(admin, "DEBUG STALL 0 1500") == "OK"
            time.sleep(0.1)
            running.sendall(b"STATUS\n")
            time.sleep(0.1)
            queued.sendall(b"AUDIT\n")
            kept.s.sendall(b"K 5 RESOURCES\n")
            c.sendall(b"".join(deposit(s, 0) for s in range(4)) * many)  # not read before the stop
            time.sleep(0.1)
            node.p.send_signal(signal.SIGTERM)
            got = [s.makefile("rb").read() for s in (running, queued, kept.s, idle.s)]
            assert got[0].startswith(b"role=n ") and got[0].endswith(b" reduced=0\n"), got
            assert got[1:] == [b"NO stopping\n", b"5 NO stopping\n", b""], got
            answers = c.makefile("rb").read()
            at = done = 0
            while at < len(answers):
                length, _, _, status = struct.unpack_from("<IBBH", answers, at)
                assert status == fc.OK and 48 <= length <= len(answers) - at, (status, length)
                at, done = at + length, done + 1
            assert done == 4 * many, done
            assert node.p.wait(30) == 0, node.p.returncode
        node = Node(args)
        assert [fc.balance(base, i)[1] for i in ids] == [n + many for n in before]
        node.stop(signal.SIGTERM)
    finally:
        node.kill()


def c13(work, lease):
    base, (admin,) = free_ports(2)[0], free_ports(1)
    node = Node(["--shards", "2", "--port", str(base), "--data-dir", f"{work}/limits", "--admin-port", str(admin),
                 "--debug-admin", *lease])

    def frame(kind, op, req_id, target=bytes(16), args=b""):
        return struct.pack("<IBBHIIQ16sQ", 48 + len(args), kind, 0, 0, op, 0, req_id, target, 0) + args

    try:
        fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port")
        assert fc.ask(admin, "DEBUG STALL 0 1500") == "OK"
        asked = [socket.create_connection(("127.0.0.1", admin), 10) for _ in range(20)]
        for i, s in enumerate(asked):
            s.sendall(b"RESOURCES\n")
            time.sleep(0.1 if i == 0 else 0.005)
        health = fc.ask(admin, "HEALTH")
        assert " adm_q=16 adm_q_hw=16 adm_busy=3 " in health, health
        assert " s1.refused_followup=" in fc.ask(admin, "GAUGES")
        got = sorted(s.makefile().read().split("=")[0] for s in asked)
        assert got == ["NO busy\n"] * 3 + ["rss_kb"] * 17, got

        own, other = (fc.oid_bytes(fc.create_here(base + s)) for s in range(2))
        with socket.create_connection(("127.0.0.1", base), 10) as c, c.makefile("rb") as answers:
            c.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

            def answer():
                head = answers.read(48)
                length, _, _, status, _, _, req_id = struct.unpack_from("<IBBHIIQ", head)
                answers.read(length - 48)
                return req_id, status

            def gauge(name):
                return int(re.search(rf" s0\.{name}=(\d+)", fc.ask(admin, "GAUGES 0"))[1])

            settled = lambda: gauge("wal_durable_lsn") + 1 == gauge("wal_next_lsn")  # noqa: E731
            fc.wait(settled, "a flush")
            flushes = gauge("wal_flushes")
            c.sendall(b"".join(frame(1, fc.OP_DEPOSIT, i, own, struct.pack("<qQ", 1, 1)) for i in range(64)))
            assert sorted(answer() for _ in range(64)) == [(i, fc.OK) for i in range(64)]
            fc.wait(lambda: gauge("wal_flushes") > flushes, "the count")
            assert gauge("wal_flushes") == flushes + 1

            topology = frame(4, 0, 0)

            def cpu():  # of the busiest thread, in ns
                tasks = f"/proc/{node.p.pid}/task"
                return {t: int(open(f"{tasks}/{t}/schedstat").read().split()[0]) for t in os.listdir(tasks)}

            for _ in range(50):
                before = cpu()
                for _ in range(20):
                    c.sendall(topology)
                    answer()
                    time.sleep(0.005)
                after = cpu()
                wake = max(after[t] - before[t] for t in after) // 20
                if wake < 1_000_000:  # 50 us of them awake for nothing; snc_server does more in between
                    break
            else:
                raise AssertionError(f"{wake} ns for each request")

            assert fc.ask(admin, "DEBUG STALL 1 3000") == "OK"
            time.sleep(0.05)
            sent, answered = 0, None
            while not answered:  # each in a message of its own, as the topology is answered in between
                sent += 1
                c.sendall(frame(1, fc.OP_GET_BALANCE, sent, other) + topology)
                answered, status = answer()
                assert sent <= 4096, sent
            assert (answered, status) == (2049, 9), (sent, answered, status)  # E_OVERLOADED
    finally:
        node.kill()


def c14(work, lease):
    base, (admin,) = free_ports(2)[0], free_ports(1)
    cpus = sorted(os.sched_getaffinity(0))[1::-1]  # the higher one first
    args = ["--port", str(base), "--data-dir", f"{work}/pinned", "--admin-port", str(admin), "--debug-admin",
            "--cpus", ",".join(map(str, cpus)), *lease]
    if len(cpus) < 2:
        args += ["--shards", "2"]
    node = Node([*args, "--group-commit-us", "1000000"])
    try:
        fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port")
        other = Node(["--shards", "1", "--port", str(base + 2), "--data-dir", f"{work}/second", *lease])
        other.stop(signal.SIGTERM)
        assert node.uuid != other.uuid

        acct = fc.create_here(base)
        accounts = fc.ask(admin, "AUDIT")
        lsn = lambda: re.search(r" s0\.wal_next_lsn=(\d+)", fc.ask(admin, "GAUGES 0"))[1]  # noqa: E731
        before = lsn()
        for balance, email_len in (-1, 1), (0, 65):
            st, _, oid, body = fc.request(base, 2, fc.ACCOUNT, bytes(16), struct.pack(
                "<qQBB6s64s96s", balance, 1, email_len, 1, b"", b"e", b"n"))
            assert st != fc.OK and oid == bytes(16) and body == b"", (st, oid, body)
        time.sleep(0.05)
        assert lsn() == before and fc.ask(admin, "AUDIT") == accounts

        had = fc.balance(base, acct)[1]
        with socket.create_connection(("127.0.0.1", base), 10) as c:
            c.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
            c.sendall(struct.pack("<IBBHIIQ16sQqQ", 64, 1, 0, 0, fc.OP_DEPOSIT, 0, 1, fc.oid_bytes(acct), 0, 5, 1))
            fc.wait(lambda: lsn() != before, "the write")
        assert " s0.wal_undurable=1 " in fc.ask(admin, "GAUGES 0")  # its answer still waits
        assert fc.balance(base, acct) == (fc.OK, had + 5)

        def used():
            tasks = f"/proc/{node.p.pid}/task"
            # with the time spent waiting for a busy CPU
            return {t: sum(map(int, open(f"{tasks}/{t}/schedstat").read().split()[:2])) for t in os.listdir(tasks)}

        for shard in range(2):
            start = used()
            assert fc.ask(admin, f"DEBUG STALL {shard} 400") == "OK"
            time.sleep(0.5)
            end = used()
            busy = max(end, key=lambda t: end[t] - start.get(t, 0))
            assert os.sched_getaffinity(int(busy)) == {cpus[shard % len(cpus)]}, (shard, cpus)
        node.stop(signal.SIGTERM)
        node = Node(args)
        fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port")
        assert fc.ask(admin, "AUDIT").split()[1] == accounts.split()[1], accounts
        assert fc.balance(base, acct) == (fc.OK, had + 5)
    finally:
        node.kill()

    (nobody,) = free_ports(1)
    t = time.time()
    got = subprocess.run([se.SERVER, "--shards", "1", "--port", str(base), "--data-dir", f"{work}/unleased", "--leases",
                          f"127.0.0.1:{nobody}", *lease[2:]], capture_output=True, timeout=60)
    took = time.time() - t
    assert got.returncode != 0 and 5 <= took < 10, (took, got)


def c15(work, lease):
    base = free_ports(4)[0]
    (admin,) = free_ports(1)
    node = Node(["--shards", "4", "--port", str(base), "--data-dir", f"{work}/defaults", "--admin-port", str(admin),
                 "--debug-admin", *lease])

    def balance_of(oid):
        return struct.pack("<IBBHIIQ16sQ", 48, 1, 0, 0, fc.OP_GET_BALANCE, 0, 0, oid, 0)

    def unread(a, b):  # bytes sent from port a to port b that no program has read
        n = 0
        for line in open("/proc/net/tcp").read().splitlines()[1:]:
            _, local, remote, _, queues, *_ = line.split()
            ends = int(local[-4:], 16), int(remote[-4:], 16)
            tx, rx = (int(q, 16) for q in queues.split(":"))
            n += tx if ends == (a, b) else rx if ends == (b, a) else 0
        return n

    try:
        fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port")
        sizes = [os.path.getsize(os.path.join(d, f)) for d, _, files in os.walk(f"{work}/defaults") for f in files
                 if f.endswith(".wal")]
        assert sizes == [64 << 20] * 4, sizes

        ids = [fc.oid_bytes(fc.create_here(base + s)) for s in range(4)]
        with socket.create_connection(("127.0.0.1", base), 10) as c:
            c.settimeout(1)
            many, sent = balance_of(ids[0]) * 4096, 0
            with contextlib.suppress(TimeoutError):
                while sent < 64 << 20:
                    sent += c.send(many[sent % 48:])
            me = c.getsockname()[1]
            size = struct.unpack("<I", c.recv(4, socket.MSG_PEEK))[0]
            held = (sent - unread(me, base)) // 48 * size - unread(base, me)
            assert 1 << 20 <= held < 5 << 18, (sent, held)  # with the requests read and not yet run

        for shard in 1, 2, 3:
            assert fc.ask(admin, f"DEBUG STALL {shard} 4000") == "OK"
        time.sleep(0.05)
        with socket.create_connection(("127.0.0.1", base), 30) as c, c.makefile("rb") as answers:
            sender = threading.Thread(target=c.sendall, args=(b"".join(map(balance_of, ids[1:])) * 50000,))
            sender.start()
            got = collections.Counter()
            for _ in range(150000):
                length, _, _, status = struct.unpack_from("<IBBH", answers.read(48))
                answers.read(length - 48)
                got[status] += 1
            sender.join()
        assert got == {fc.OK: 131072, 9: 150000 - 131072}, got  # E_OVERLOADED
    finally:
        node.kill()


def c16(work, lease):
    base, (admin,) = free_ports(9)[0], free_ports(1)
    args = ["--shards", "8", "--port", str(base), "--data-dir", f"{work}/busy", "--admin-port", str(admin),
            "--debug-admin", *lease]
    log = f"{work}/trace.log"
    limits = lambda: resource.setrlimit(resource.RLIMIT_NOFILE, (4096, 4096))  # noqa: E731
    fact = lambda line, name: int(re.search(rf"\b{name}=(\d+)", fc.ask(admin, line))[1])  # noqa: E731
    with open(log, "w") as f:
        node = Node(args, stderr=f, preexec_fn=limits, env=os.environ | {
            "LD_PRELOAD": f"{work}/fail_calls.so", "FAIL": "smallsend", "SNC_TRACE": "1"})
    try:
        fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port")
        assert fc.ask(admin, "AUDIT x") == "NO AUDIT NAME needs --audit-dir on this node"

        whole = len(ask_raw(admin, b"GAUGES\n")[0])
        with socket.socket() as s:
            s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 1)
            s.connect(("127.0.0.1", admin))
            s.sendall(b"GAUGES\n")
            fc.wait(lambda: s.recv(1, socket.MSG_PEEK), "an answer begun")
            assert [fact("HEALTH", n) for n in ("adm_out", "adm_write_failed")] == [1, 0]
            s.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
        fc.wait(lambda: [fact("HEALTH", n) for n in ("adm_out", "adm_write_failed")] == [0, 1], "broken off")
        slow, sent_at, t = [], [], time.time()
        for _ in range(65):
            s = socket.socket()
            s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 1)
            s.connect(("127.0.0.1", admin))
            sent_at.append(time.monotonic())
            s.sendall(b"GAUGES\n")
            slow.append(s)
            fc.wait(lambda: s.recv(1, socket.MSG_PEEK), "an answer begun")
        fc.wait(lambda: fact("HEALTH", "adm_write_evicted") >= 1, "the oldest closed")
        # HEALTH's own answer needs a place too, so it closes another.
        assert fact("HEALTH", "adm_out") <= 64 and fact("HEALTH", "adm_out_hw") == 64
        gone = fact("HEALTH", "adm_write_evicted")
        took = lambda s: len(s.makefile("rb").read())  # noqa: E731
        assert all(took(s) < whole // 2 for s in slow[:gone]) and took(slow[32]) > whole // 2  # the oldest, no other
        slow[-1].settimeout(1)
        while time.time() - t < 3:  # one that takes a little at a time gets no longer
            slow[-1].recv(64)
            time.sleep(0.1)
        fc.wait(lambda: fact("HEALTH", "adm_out") <= 1, "the others closed")
        assert 4.8 < time.time() - t < 7.5, time.time() - t
        ends = lambda: [fact("HEALTH", n) for n in ("adm_write_timeouts", "adm_write_evicted")]  # noqa: E731
        fc.wait(lambda: sum(ends()) >= 64, "each counted")  # that 1 may be the last of these
        late, gone = ends()
        assert late + gone == 64 and late > 50, (late, gone)  # one took its answer
        for s in slow:
            s.close()
        said = re.findall(r"^T (\d+) \d+ admin_write_timeout sent=(\d+) of=(\d+)$", open(log).read(), re.M)
        assert len(said) == late and all(0 < int(sent) < int(of) for _, sent, of in said), said
        assert abs(int(said[0][2]) - whole) < whole // 4, (said[0], whole)
        waited = [int(ns) / 1e9 - began for (ns, *_), began in zip(said[-30:], sent_at[-30:])]
        assert 5 <= min(waited) < 5.65, waited  # a socket's own timeout may come an eighth late (Linux timer wheel)

        assert ask_raw(admin, b"HEALT")[0] == b""
        for n in range(2, 7):
            k = Kept(admin)
            k.s.sendall(b"K 1 HEAL")
            assert k.line() == b""
            fc.wait(lambda: fact("HEALTH", "adm_timeouts") == n, "all counted")
        got = re.findall(r"^T \d+ \d+ (admin_read_fail.*) read_ms=(\d+\.\d) bytes=(\d+)$", open(log).read(), re.M)
        assert [(a, c) for a, _, c in got] == [("admin_read_fail", "5")] + [("admin_read_fail kept", "8")] * 5, got
        took = [float(ms) for _, ms, _ in got]
        assert 499 <= min(took) < 550, took

        kept = []
        for i in range(65):
            assert not i or fact("HEALTH", "adm_kept") == i
            kept.append(Kept(admin))
        assert kept[0].line() == b"" and fact("HEALTH", "adm_kept") == 64
        for k in kept:
            k.s.close()
        node.stop(signal.SIGTERM)

        os.makedirs(f"{work}/audits/sub")
        node = Node([*args, "--shards", "9", "--data-dir", f"{work}/nine", "--group-commit-us", "300000",
                     "--audit-dir", f"{work}/audits"])
        fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port")
        assert fc.ask(admin, "GAUGES") == "NO GAUGES <shard> needed above 8 shards, shard < 9"
        assert fc.ask(admin, "AUDIT sub") == "NO cannot write sub: not a regular file"
        ids = [fc.oid_bytes(fc.create_here(base + s)) for s in range(2)]
        assert all(fact("RESOURCES", n) == 0 for n in ("waiters", "emits_in_flight", "wal_undurable"))
        with socket.create_connection(("127.0.0.1", base), 10) as c:
            c.sendall(struct.pack("<IBBHIIQ16sQqQ", 64, 1, 0, 0, fc.OP_DEPOSIT, 0, 1, ids[0], 0, 5, 1) * 3)
            time.sleep(0.05)
            assert [fact("RESOURCES", n) for n in ("waiters", "wal_undurable")] == [3, 3]
            for _ in range(3):
                assert len(c.recv(56, socket.MSG_WAITALL)) == 56
            assert fact("RESOURCES", "heap_live") > 0
    finally:
        node.kill()


def c17(work, lease):
    base, (admin,) = free_ports(2)[0], free_ports(1)
    out = f"{work}/lists"
    os.makedirs(out)
    args = ["--shards", "2", "--port", str(base), "--data-dir", f"{work}/counted", *lease]
    node = Node(args)
    listening = {l.split()[9] for l in open(f"/proc/{node.p.pid}/net/tcp") if l.split()[3] == "0A"}
    mine = {os.readlink(f"/proc/{node.p.pid}/fd/{f}") for f in os.listdir(f"/proc/{node.p.pid}/fd")}
    assert sum(f"socket:[{inode}]" in mine for inode in listening) == 2  # no --admin-port, no admin port
    node.stop(signal.SIGTERM)

    facts = lambda line: dict(x.split("=", 1) for x in fc.ask(admin, line).split() if "=" in x)  # noqa: E731
    fact = lambda line, name: int(facts(line)[name])  # noqa: E731
    node = Node([*args, "--admin-port", str(admin), "--audit-dir", out, "--checkpoint-s", "0"],
                env=os.environ | {"LD_PRELOAD": f"{work}/fail_calls.so", "FAIL": "rename:2"})
    try:
        fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port")
        block = facts("HEALTH")["leases"]
        assert block == facts("STATUS")["leases"]

        # Records: each operation is one flush of its own here.
        a, b = (rr.Client(base + s) for s in (0, 1))
        near, far = a.create(100), b.create(100)
        lo, hi = map(int, block.split("-"))
        assert [struct.unpack("<Q", i[:8])[0] & (1 << 56) - 1 for i in (near, far)] == [lo, lo + 1] and lo + 1 < hi, block

        def logged():
            lsns = lambda: [fact("GAUGES", f"s{s}.wal_next_lsn") for s in (0, 1)]  # noqa: E731
            was = None
            while was != (was := lsns()):  # what a transfer sends goes on after its answer
                time.sleep(0.2)
            g = facts("GAUGES")
            assert all(g[f"s{s}.consistent"] == "1" for s in (0, 1)), g
            for s in (0, 1):
                again = int(g[f"s{s}.wal_next_lsn"]) - int(g[f"s{s}.committed_start_lsn"])
                assert int(g[f"s{s}.wal_replay_records"]) == again > 0, g
            return [int(g[f"s{s}.{n}"]) for n in ("wal_next_lsn", "wal_flushes") for s in (0, 1)]

        def step(ask):
            was = logged()
            r = ask()
            assert r[0] == 0, r
            return [n - o for n, o in zip(logged(), was)]

        assert step(lambda: a.ask(rr.EXEC, rr.DEPOSIT, near, rr.amount(5))) == [1, 0, 1, 0]
        assert step(lambda: a.ask(rr.EXEC, rr.BALANCE, near)) == [0, 0, 0, 0]
        # Debit and settle here, the credit there; that the recipient then forgets the transfer is not logged.
        pay = lambda to: a.ask(rr.EXEC, rr.TRANSFER, near, struct.pack("<16sqQ", to, 1, 1))  # noqa: E731
        assert step(lambda: pay(far)) == [2, 1, 2, 1]
        assert b.ask(rr.EXEC, rr.BALANCE, far)[4] == 2  # its version: created, credited

        # Memory, as the system sees it.
        was = facts("RESOURCES")
        for _ in range(200):
            a.create(1)
        now, status = facts("RESOURCES"), open(f"/proc/{node.p.pid}/status").read()
        assert int(now["heap_live"]) - int(was["heap_live"]) >= 200 * 200, (was, now)
        for name, key in [("rss_kb", "VmRSS"), ("hwm_kb", "VmHWM")]:
            assert abs(int(now[name]) - int(re.search(rf"{key}:\s+(\d+)", status)[1])) < 2048, (name, now, status)

        # The list's file. The second rename fails.
        ids = fc.ask(admin, "AUDIT list")
        assert ids == "AUDIT 202 405 0 1 0 0", ids
        first = open(f"{out}/list").read()
        assert fc.ask(admin, "AUDIT list") == "NO cannot write list: No space left on device"
        assert open(f"{out}/list").read() == first and os.listdir(out) == ["list"]
        seen, kept, done = set(), set(), threading.Event()

        def watch():
            while not done.is_set():
                seen.update(n for n in os.listdir(out) if n != "list")
                text = open(f"{out}/list").read()
                assert text.count("\n") == 202 and text[-1] == "\n", text
                kept.add(text)

        with concurrent.futures.ThreadPoolExecutor(1) as pool:
            watching = pool.submit(watch)
            try:
                for _ in range(300):
                    assert a.ask(rr.EXEC, rr.DEPOSIT, near, rr.amount(1))[0] == 0
                    assert fc.ask(admin, "AUDIT list").startswith("AUDIT 202 ")
            finally:
                done.set()
            watching.result()
        assert len(kept) > 10
        assert len(seen) > 5 and all(re.fullmatch(r"\.audit-[0-9a-f]{16}", n) for n in seen), seen
        os.unlink(f"{out}/list")
        os.rmdir(out)
        assert fc.ask(admin, "AUDIT list") == "NO cannot write list: No such file or directory"

        # No descriptor left for a new connection.
        c = Kept(admin)
        # The limit is the lowest free number: an accept that waits already holds one that /proc does not show.
        # One in use may be that of a connection just closed: look for 200 ms.
        used = 1 << 20
        for _ in range(20):
            now = {int(f) for f in os.listdir(f"/proc/{node.p.pid}/fd")}
            used = min({used, *range(len(now) + 1)} - now)
            time.sleep(0.01)
        limit = resource.prlimit(node.p.pid, resource.RLIMIT_NOFILE, (used, resource.getrlimit(resource.RLIMIT_NOFILE)[1]))
        waiting = [socket.create_connection(("127.0.0.1", admin), 10) for _ in range(used)]
        time.sleep(0.3)
        failed = lambda: int(re.search(r" adm_accept_fail=(\d+)", c.ask(b"K 1 HEALTH").decode())[1])  # noqa: E731
        was, t = failed(), time.monotonic()
        time.sleep(1)
        rate = (failed() - was) / (time.monotonic() - t)
        assert 50 < rate <= 105, (was, rate)  # it rests 10 ms after each
        resource.prlimit(node.p.pid, resource.RLIMIT_NOFILE, limit)
        for s in waiting:
            s.close()
    finally:
        node.kill()


def c18(work, lease):
    base, admin = free_ports(2)
    later = f"{work}/later"
    open(later, "w").close()
    node = Node(["--shards", "1", "--port", str(base), "--admin-port", str(admin), "--data-dir", f"{work}/hour",
                 "--checkpoint-s", "1", *lease], env=os.environ | {"LD_PRELOAD": f"{work}/fail_calls.so", "LATER": later})
    try:
        c = rr.Client(base)
        a = c.create(0)
        used, kept = c.ask(rr.OPEN)[3], c.ask(rr.OPEN)[3]
        born = time.time()

        def again(sid):  # the same request each time: answered from the session while there is one
            return c.ask(rr.EXEC, rr.DEPOSIT, a, sid + struct.pack("<Q", 1) + rr.amount(1), rr.SEQUENCED)

        assert again(used)[0] == 0 and again(used)[2] & 4

        def at(seconds):  # since the sessions were made, and two checkpoints later
            os.truncate(later, max(0, int(seconds - (time.time() - born))))
            done = int(re.search(r"ckpts=(\d+)", fc.ask(admin, "RESOURCES"))[1])
            fc.wait(lambda: int(re.search(r"ckpts=(\d+)", fc.ask(admin, "RESOURCES"))[1]) >= done + 2, "two checkpoints")

        at(3580)
        r = again(used)
        assert r[0] == 0 and r[2] & 4, r
        r = again(kept)  # its first change: now it was used
        assert r[0] == 0 and not r[2] & 4, r
        at(3605)
        assert again(used)[0] == rr.EXPIRED
        r = again(kept)
        assert r[0] == 0 and r[2] & 4, r
    finally:
        node.kill()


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
        assert not os.path.exists(d)

        log = f"{work}/first.log"
        with open(log, "w") as f:
            node = Node(args, stderr=f)
        assert open(log).read().count("snc: superblock placement ") == 1, open(log).read()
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
        rc, said = se.run(args + ["--port", str(port2), "--data-dir", f"{work}/other"], want_line=False)
        assert rc == 1 and f"cannot listen on admin port 127.0.0.1:{admin}: Address already in use\n" in said, said
        got = subprocess.run([se.SERVER, *args, "--admin-port", "0", "--data-dir", f"{work}/none"], capture_output=True,
                             text=True, timeout=30)
        assert got.returncode in (1, -signal.SIGABRT), got  # snc_server aborts, against D4 (docs/RUST_BUILD_PLAN.md 5)
        assert got.stderr == f"bind 127.0.0.1:{port}: Address already in use\n", got
        assert not os.path.exists(f"{work}/none")
        print("c4 a directory or a port in use: refused; for a client port nothing is made")

        got, took = ask_raw(admin, b"HEALT")
        assert got == b"" and 0.4 < took < 3, (got, took)
        assert ask_raw(admin, b"x" * (64 << 10) + b"\n")[0] == b"NO unknown request\n"
        assert ask_raw(admin, b"x" * ((64 << 10) + 1))[0] == b"NO line too long\n"
        assert ask_raw(admin, b"STATUS\nHEALTH\n")[0].count(b"\n") == 1
        for _ in range(20):  # again where 300 connections take the 0.5 s that each may wait
            evicted = int(re.search(r" adm_evicted=(\d+)", fc.ask(admin, "HEALTH"))[1])
            t = time.time()
            idle = [socket.create_connection(("127.0.0.1", admin), 10) for _ in range(300)]
            health = fc.ask(admin, "HEALTH")
            assert health.startswith("role=n "), health
            enough = time.time() - t < 0.4
            if enough:  # with HEALTH's own, 301 connections for 256 places: the 45 oldest went, and no other
                gone, _, _ = select.select(idle, [], [], 0)
                assert gone == idle[:45], [idle.index(s) for s in gone]
                assert int(re.search(r" adm_evicted=(\d+)", health)[1]) - evicted == 45, health
            for s in idle:
                s.close()
            if enough:
                break
        else:
            raise AssertionError(health)
        # snc_server counts after a round, when HEALTH's own may have left.
        fc.wait(lambda: re.search(" adm_half=0 adm_half_hw=25[56] ", fc.ask(admin, "HEALTH")), "none left")

        def three_counted():  # each may stay for 0.5 s only, and HEALTH's own may be counted with them
            silent = [socket.create_connection(("127.0.0.1", admin), 10) for _ in range(3)]
            try:
                for _ in range(8):
                    if " adm_half=3 " in fc.ask(admin, "HEALTH"):
                        return True
                    time.sleep(0.05)
            finally:
                for s in silent:
                    s.close()

        fc.wait(three_counted, "three counted")
        print("c5 admin port: half a line, a long line, bytes after the line, 300 silent connections")

        good = struct.pack("<IBBHIIQ16sQ", 48, 1, 0, 0, 1, 0, 1, bytes(16), 0)  # no such object: answered at once
        paid = fc.create_here(port)
        had = fc.balance(port, paid)[1]
        deposit = struct.pack("<IBBHIIQ16sQqQ", 64, 1, 0, 0, fc.OP_DEPOSIT, 0, 1, fc.oid_bytes(paid), 0, 1, 1)
        with socket.create_connection(("127.0.0.1", port), 10) as other:
            for size in (0, 47, 48 + (64 << 10) + 1, 0xffffffff):
                with socket.create_connection(("127.0.0.1", port), 10) as c:
                    c.sendall(good)
                    assert len(c.recv(48, socket.MSG_WAITALL)) == 48
                    c.sendall(good + deposit * 2 + struct.pack("<I", size))
                    got = c.recv(4096)
                    assert got == b"", (size, len(got))
            other.sendall(good)
            assert len(other.recv(48, socket.MSG_WAITALL)) == 48
        assert fc.balance(port, paid) == (fc.OK, had + 4 * 2)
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
        node = Node(["--shards", "1", "--host", "127.0.0.3", *auth.args], last="snc_server shards=")  # without --port
        assert " ports 7400-7400 " in node.out, node.out
        node.stop(signal.SIGTERM)
        node = Node(["--shards", "2", "--port", "65535", "--host", "127.0.0.4", *auth.args], last="snc_server shards=")
        assert " ports 65535-65536 " in node.out, node.out  # the second wraps to 0: any free port
        node.stop(signal.SIGTERM)
        print("c7 in memory")

        c8(["--shards", "1", "--debug-admin", "--port", str(port), "--admin-port", str(admin), *auth.args], admin)
        print("c8 kept admin connections")
        c9(work, ["--shards", "1", "--port", str(port), *auth.args], port)
        print("c9 damaged directories")
        c10(work, ["--shards", "1", "--port", str(port)], port)
        print("c10 answers of a lease authority that must not be used")
        c11(work, auth.args, port)
        print("c11 refused system calls")
        c12(work, auth.args)
        print("c12 a stop with work under way")
        c13(work, auth.args)
        print("c13 limits")
        c14(work, auth.args)
        print("c14 a refused create, a client gone, CPUs, waiting for a block")
        c15(work, auth.args)
        print("c15 limits by default")
        c16(work, auth.args)
        print("c16 slow and silent admin clients, RESOURCES")
        c17(work, auth.args)
        print("c17 what the admin port counts, AUDIT NAME's file")
        c18(work, auth.args)
        print("c18 a session's hour")
        print("test_server_cli: ok")
    finally:
        if node:
            node.kill()
        auth.stop()
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
