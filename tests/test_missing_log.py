#!/usr/bin/env python3
"""Reclaimed, left over, or lost? The checkpoint's manifest says which log streams a data directory has and where each
begins (rules E and L, docs/RUST_STAGE2_DESIGN.md). One node, real processes; tests/run_on_engine.py runs it on
snc_rs_server too.

  lost     segments, a stream or wal/ removed by hand: refused, except the newest segment, which one copy cannot show
  start    a start that writes nothing new, killed after each of its calls that change or sync a name (tests/cut.c)
  counts   the same for a change of the shard count, down and up, where objects had moved and were deleted since; then
           each count starts, with every object and none of the deleted
  stranger a leftover stream that holds what the checkpoint's state contradicts: refused, and kept; one with other bytes
           at equal versions goes, and the checkpoint's stay
  none     a first start killed before its checkpoint, also with only its second stream there: the next one that serves
           has a checkpoint on record
  delete   killed right after a checkpoint, with a delete nobody was told of still in memory: starts

Usage: test_missing_log.py BUILD_DIR [CASE ...]"""
import concurrent.futures
import glob
import os
import re
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import threading
import time

ONLY = sys.argv[2:]
sys.argv = sys.argv[:2]
import test_fail_closed as fc  # noqa: E402
import witness_state  # noqa: E402
from ports import free_ports  # noqa: E402

CUT = re.compile(r"cut after \w+ (\S+)")
BUILD = os.path.abspath(sys.argv[1])
RUST = os.path.basename(os.path.realpath(f"{BUILD}/snc_server")) == "snc_rs_server"


def segments(d, s):
    return sorted(glob.glob(f"{d}/wal/s{s:03}/*.wal"))


def copy(d, to):
    """The log as a sparse file, as it is mostly zeros; not the superblock, whose blocks must exist."""
    whole = ["--sparse=never", "--reflink=never", f"{d}/superblock.a", f"{d}/superblock.b"]
    for args in ["-a", "--sparse=always", d], whole:
        with Server.ports:
            p = subprocess.Popen(["cp", *args, to])
        assert p.wait() == 0


def fork(path, ids):
    """Each account's records get another balance, as in a history that split: equal versions, other bytes."""
    with open(path, "r+b") as f:
        log = bytearray(f.read())
        n = 0
        for oid in ids:
            at = log.find(fc.oid_bytes(oid))
            while at >= 0:
                r = at - 24  # the ID's place in a record
                size, = struct.unpack_from("<I", log, r + 4)
                if 56 < size <= 512 and struct.unpack_from("<I", log, r)[0] == fc.crc32c(log[r + 4:r + size]):
                    log[r + 56] ^= 0xFF
                    struct.pack_into("<I", log, r, fc.crc32c(log[r + 4:r + size]))
                    n += 1
                at = log.find(fc.oid_bytes(oid), at + 1)
        f.seek(0)
        f.write(log)
    return n


def checkpoint(d):
    slots = []
    for n in "ab":
        with open(f"{d}/superblock.{n}", "rb") as f:
            for at in (0, fc.SB_SPACING):
                f.seek(at)
                sb = f.read(64)
                if sb[:8] == b"SNCSUPR1":
                    slots.append(struct.unpack_from("<Q24xQ", sb, 16))
    return max(slots)[1]


class Server:
    ports = threading.Lock()
    started = []

    def __init__(self, d, lease, shards, *flags, env=None):
        with self.ports:  # any program started meanwhile would hold the probing sockets for a moment
            self.base, (self.admin,) = free_ports(1, shards)[0], free_ports(1)
            self.p = subprocess.Popen(
                [f"{BUILD}/snc_server", "--shards", str(shards), "--port", str(self.base), "--admin-port",
                 str(self.admin), "--data-dir", d, *lease, *flags],
                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env=os.environ | (env or {}))
            self.started.append(self.p)
        self.shards = shards
        self.out = ""
        self.later = []  # the lines after the start
        self.up = False
        for line in self.p.stdout:
            self.out += line
            if line.startswith("space uuid "):
                fc.wait(lambda: fc.ask(self.admin, "HEALTH", 1) or self.p.poll() is not None, "admin port")
                self.up = self.p.poll() is None
                break
        if self.up:
            threading.Thread(target=self.later.extend, args=(self.p.stdout,), daemon=True).start()
        else:
            self.p.wait()

    def create(self, n):
        assert self.up, self.out
        args = struct.pack("<qQBB6s64s96s", 0, 1, 1, 1, b"", b"e", b"n")
        made = [fc.request(self.base + i % self.shards, 2, fc.ACCOUNT, args=args) for i in range(n)]
        assert all(m[0] == fc.OK for m in made), made
        return ["{:016x}{:016x}".format(*struct.unpack("<QQ", m[2])) for m in made]

    def delete(self, oid):
        st, *_ = fc.request(self.base, 3, 0, fc.oid_bytes(oid))
        assert st == fc.OK, st

    def held(self, ids):
        got = {oid: fc.balance(self.base, oid)[0] for oid in ids}
        assert set(got.values()) <= {fc.OK, 1}, got
        return {oid for oid, st in got.items() if st == fc.OK}

    def end(self, sig=signal.SIGTERM):
        self.p.send_signal(sig)
        self.p.wait()


class Case:
    def __init__(self, work, lease, lib):
        self.work, self.lease, self.lib = work, lease, lib

    def server(self, d, shards, *flags, **kw):
        return Server(d, self.lease, shards, *flags, **kw)

    def checkpointed(self, d, shards):
        """A start that ends right behind a checkpoint of its own."""
        before = checkpoint(d)
        s = self.server(d, shards, "--checkpoint-s", "1")
        assert s.up, s.out
        fc.wait(lambda: checkpoint(d) > before, "checkpoint")
        s.end()

    def holds(self, d, shards, live, gone=()):
        s = self.server(d, shards)
        assert s.up, f"{shards} shards: {s.out[-600:]}"
        assert (s.p.poll(), s.held([*live, *gone])) == (None, set(live)), f"{shards} shards"
        s.end()

    def cut_until(self, base, shards, at, done):
        """`base` after a start with `shards` killed at its first call on a path with `at` that leaves done(directory)."""
        for n in range(1, 40):
            d = f"{base}+"
            copy(base, d)
            s = self.server(d, shards, env={"LD_PRELOAD": self.lib, "DATA": d, "CUT": str(n), "CUT_AT": at})
            assert s.p.poll() == 99, s.out
            if done(d):
                return d
            shutil.rmtree(d)
        raise AssertionError(at)

    def cuts(self, base, shards, then, live, gone=(), at=None):
        """Kills a start with `shards` after each counted call; on a copy of what is left, each count of `then` starts."""
        def one(n):
            d = f"{self.work}/cut-{os.path.basename(base)}-{shards}-{n}"
            copy(base, d)
            env = {"LD_PRELOAD": self.lib, "DATA": d, "CUT": str(n)} | ({"CUT_AT": at} if at else {})
            s = self.server(d, shards, env=env)
            if s.up:
                s.end()
                shutil.rmtree(d)
                return None
            s.out += s.p.stdout.read()
            assert s.p.returncode == 99, s.out
            for count in then:
                copy(d, f"{d}-{count}")
                try:
                    self.holds(f"{d}-{count}", count, live, gone)
                except AssertionError as e:
                    raise AssertionError(f"{CUT.search(s.out)[0]}, then {e}") from e
                shutil.rmtree(f"{d}-{count}")
            shutil.rmtree(d)
            return CUT.search(s.out)[1]

        seen, n = [], 1
        with concurrent.futures.ThreadPoolExecutor(4) as pool:
            while None not in seen:
                seen += pool.map(one, range(n, n + 8))
                n += 8
        return [c for c in seen if c]

    def lost(self):
        base = f"{self.work}/lost"
        s = self.server(base, 2)
        ids = s.create(20)
        s.end()
        self.checkpointed(base, 2)
        for _ in range(2):
            s = self.server(base, 2)
            ids += s.create(20)
            s.end()

        def drop(s, which):
            return lambda d: [os.unlink(f) for f in segments(d, s)[which]]

        def end_early(d):
            """The log ends before the start: its first flush stays, and nothing behind shows that there was more."""
            with open(segments(d, 1)[0], "r+b") as f:
                f.seek(8192)
                f.write(bytes(os.path.getsize(f.name) - 8192))

        def empty_left(d):
            """Only the segment of a later start stays, and nobody wrote to it."""
            self.server(d, 2).end()
            assert len(segments(d, 1)) > 1
            drop(1, slice(-1))(d)

        for name, damage, shards, refused in [
                ("nothing", lambda d: None, 2, None),
                ("nothing, start with 4", lambda d: None, 4, None),
                ("s001's segments", drop(1, slice(None)), 2, "s001 has no segment, but"),
                ("s001's oldest", drop(1, slice(0, 1)), 2, "WAL missing records before"),
                ("all but s001's empty newest", empty_left, 2, "WAL missing records before"),
                ("s001", lambda d: shutil.rmtree(f"{d}/wal/s001"), 2, "s001 has no segment, but"),
                ("s001, start with 1", lambda d: shutil.rmtree(f"{d}/wal/s001"), 1, "s001 has no segment, but"),
                ("s001 empty", lambda d: [os.unlink(f) for f in glob.glob(f"{d}/wal/s001/*")], 1, "s001 has no segment, but"),
                ("wal/", lambda d: shutil.rmtree(f"{d}/wal"), 2, "missing: " if RUST else "s000 has no segment, but"),
                ("s001's log from its second flush on", end_early, 2, "WAL gap before segment"),
                ("s001's newest", drop(1, slice(-1, None)), 2, "")]:  # a stated limit (S2-5)
            d = f"{self.work}/case"
            copy(base, d)
            damage(d)
            before = sorted(glob.glob(f"{d}/wal/*/*"))
            s = self.server(d, shards)
            print(f"  gone: {name}: {'starts' if s.up else s.out.strip().splitlines()[-1]}")
            if refused:
                assert not s.up and refused in s.out, s.out
                assert sorted(glob.glob(f"{d}/wal/*/*")) == before
            else:
                assert s.up, s.out
                assert (len(s.held(ids)) == len(ids)) == (refused is None)
                s.end()
            shutil.rmtree(d)

        d = f"{self.work}/early"
        s = self.server(d, 2, "--checkpoint-s", "1")
        s.create(20)
        n = checkpoint(d)
        fc.wait(lambda: checkpoint(d) > n + 1, "checkpoint")
        s.end(signal.SIGKILL)
        end_early(d)
        s = self.server(d, 2)
        assert not s.up and "WAL records missing from LSN 2: the checkpoint was taken with the log up to LSN 10" in s.out, s.out

    def start(self):
        base = f"{self.work}/start"
        s = self.server(base, 2)
        ids = s.create(20)
        s.end()
        self.checkpointed(base, 2)  # nothing is written behind it, so each start replaces the newest segments
        print(f"  {len(self.cuts(base, 2, [2], ids))} cuts")

    def counts(self):
        # Objects are made in 3 streams and move with a change to 4, killed before it removes the old segments. Some that
        # left s002 are deleted then, so its old segments contradict the rest. Nothing new is written to s002, and one
        # more start leaves an all-zero file as its newest segment.
        base = f"{self.work}/counts"
        ids = []
        for _ in range(2):
            s = self.server(base, 3)
            ids += s.create(24)
            s.end()
        n = checkpoint(base)
        base = self.cut_until(base, 4, "/superblock", lambda d: checkpoint(d) > n)
        d = f"{self.work}/all-deleted"
        copy(base, d)
        s = self.server(d, 4)
        for oid in ids:
            s.delete(oid)
        s.end()
        with open(segments(d, 2)[-1], "rb") as f:
            log = f.read()
        gone = [oid for oid in ids if fc.oid_bytes(oid) not in log][::2]
        s = self.server(base, 4)
        for oid in gone:
            s.delete(oid)
        live = [oid for oid in ids if oid not in gone] + s.create(2)
        s.end()
        base = self.cut_until(base, 4, "/wal/s002", lambda d: not open(segments(d, 2)[-1], "rb").read(8).strip(b"\0"))
        assert len(segments(base, 2)) == 3
        for shards in (2, 6):
            seen = self.cuts(base, shards, [4, shards], live, gone)
            print(f"  4 to {shards}: {len(seen)} cuts, {sum(c.startswith('/wal') for c in seen)} in wal/")

    def settled(self):
        # The streams that go keep several segments that no checkpoint covers. In the first, C++ has transfers that it
        # forgot without a record once they were settled: the checkpoint has other bytes of the same version.
        base = f"{self.work}/settled"
        s = self.server(base, 4, "--checkpoint-s", "1")
        ids = s.create(32)
        for a, b in [] if RUST else zip(ids[:8], ids[9:17]):
            assert (fc.deposit(s.base, a, 100), fc.transfer(s.base, a, b, 5)) == (fc.OK, fc.OK)
        n = checkpoint(base)
        fc.wait(lambda: checkpoint(base) > n + 1, "checkpoint")
        ids += s.create(4)  # behind the checkpoint's start, so that the first segment stays
        s.end()
        gone = ids[20:32]
        for i in range(0, 12, 4):
            s = self.server(base, 4)
            for oid in gone[i:i + 4]:
                s.delete(oid)
            s.end()
        assert len(segments(base, 3)) > 2
        print(f"  {len(self.cuts(base, 2, [2, 4], ids[:20] + ids[32:], gone, at='/wal'))} cuts in wal/")

    def stranger(self):
        d, newer = f"{self.work}/stranger", f"{self.work}/newer"
        s = self.server(d, 3)
        ids = s.create(9)
        s.end()
        shutil.copytree(f"{d}/wal/s002", f"{self.work}/s002")
        copy(d, newer)
        s = self.server(newer, 3)
        for oid in ids:
            assert fc.deposit(s.base, oid, 5) == fc.OK
        s.end()

        def refused(stream):
            shutil.copytree(stream, f"{d}/wal/s002")
            kept = segments(d, 2)
            s = self.server(d, 2)
            assert not s.up and "is not one of the checkpoint's, and its last record of " in s.out, s.out
            assert kept and segments(d, 2) == kept
            shutil.rmtree(f"{d}/wal/s002")

        self.holds(d, 2, ids)
        shutil.copytree(f"{self.work}/s002", f"{d}/wal/s002")
        assert fork(segments(d, 2)[0], ids) == 3
        s = self.server(d, 2)
        assert s.up and not os.path.exists(f"{d}/wal/s002"), s.out
        assert [fc.balance(s.base, oid) for oid in ids] == [(fc.OK, 0)] * len(ids)  # the checkpoint's copies
        s.end()
        refused(f"{newer}/wal/s002")  # later versions of objects that are here
        s = self.server(d, 2)
        for oid in ids:
            s.delete(oid)
        s.end()
        refused(f"{self.work}/s002")  # objects that are not
        self.holds(d, 2, [], ids)

    def stray(self):
        # s001 goes. Its only segment holds records from before and after the checkpoint's start; behind it lies a file
        # with the name of a segment. A start with one shard, killed anywhere, loses nothing: the next one has all
        # objects or is refused.
        base = f"{self.work}/stray"
        s = self.server(base, 2, "--checkpoint-s", "1")
        ids = s.create(20)
        n = checkpoint(base)
        fc.wait(lambda: checkpoint(base) > n + 1, "checkpoint")
        n = checkpoint(base)
        ids += s.create(20)
        s.end(signal.SIGKILL)
        assert checkpoint(base) == n and len(segments(base, 1)) == 1
        size = os.path.getsize(segments(base, 1)[0])

        def one(first, what, content, n):
            d = f"{base}-{first}-{what}-{n}"
            copy(base, d)
            with open(f"{d}/wal/s001/{first:016x}.wal", "wb") as f:
                f.write(content)
            s = self.server(d, 1, env={"LD_PRELOAD": self.lib, "DATA": d, "CUT": str(n)})
            if s.up:
                s.end()
            for count in (1, 2):
                copy(d, f"{d}={count}")
                t = self.server(f"{d}={count}", count)
                seen.append(t.up)
                if t.up:
                    assert t.held(ids) == set(ids), f"{what} at {first}, cut {n}, {count} shards"
                    t.end()
                shutil.rmtree(f"{d}={count}")
            shutil.rmtree(d)
            return s.p.returncode == 99

        for first in (5, 11, 15):
            for what, content in ("zeros", bytes(size)), ("bytes", b"x" * size):
                seen, n = [], 1
                with concurrent.futures.ThreadPoolExecutor(4) as pool:
                    while all(pool.map(lambda k: one(first, what, content, k), range(n, n + 8))):
                        n += 8
                print(f"  {what} at LSN {first}: {sum(seen)} starts, {len(seen) - sum(seen)} refused")

    def none(self):
        base = f"{self.work}/none"
        env = {"LD_PRELOAD": self.lib, "DATA": base, "CUT": "1", "CUT_AT": "/ckpt"}
        s = self.server(base, 2, env=env)
        assert s.p.returncode == 99, s.out
        assert checkpoint(base) == 0
        s = self.server(base, 2)
        assert s.up, s.out
        assert checkpoint(base) > 0
        ids = s.create(10)
        s.end(signal.SIGKILL)
        self.holds(base, 2, ids)

        # Killed earlier still: only s001 is there.
        base += "-s001"
        s = self.server(base, 2, env=env | {"DATA": base})
        assert s.p.returncode == 99 and checkpoint(base) == 0, s.out
        shutil.rmtree(f"{base}/wal/s000")
        assert len(segments(base, 1)) == 1
        s = self.server(base, 2)
        assert s.up and checkpoint(base) > 0, s.out
        ids = s.create(10)
        s.end(signal.SIGKILL)
        self.holds(base, 2, ids)

    def delete(self):
        d = f"{self.work}/delete"
        s = self.server(d, 1)
        ids = s.create(20)
        s.end()
        for n in range(3):
            before = checkpoint(d)
            s = self.server(d, 1, "--checkpoint-s", "1", "--group-commit-us", "1500000")
            assert s.up, s.out
            stop = threading.Event()

            def ask():
                for oid in ids[n * 5:n * 5 + 5]:
                    try:
                        s.delete(oid)
                    except (OSError, RuntimeError):
                        return
                    if stop.is_set():
                        return
            t = threading.Thread(target=ask)
            t.start()
            fc.wait(lambda: checkpoint(d) > before, "checkpoint")
            s.end(signal.SIGKILL)
            stop.set()
            t.join()
            s = self.server(d, 1)
            assert s.up, s.out
            assert set(ids[n * 5 + 5:]) <= s.held(ids)
            s.end()


def main():
    work = tempfile.mkdtemp(prefix="snc-missing-")
    lib = f"{work}/cut.so"
    here = os.path.dirname(os.path.abspath(__file__))
    subprocess.run(["cc", "-shared", "-fPIC", "-o", lib, f"{here}/cut.c", "-ldl"], check=True)
    auth = witness_state.Authority(BUILD, work)
    try:
        for name in ONLY or ["lost", "start", "counts", "settled", "stranger", "stray", "none", "delete"]:
            t = time.time()
            getattr(Case(work, auth.args, lib), name)()
            print(f"{name}: pass, {time.time() - t:.0f} s", flush=True)
    finally:
        for p in Server.started:
            if p.poll() is None:
                p.kill()
                p.wait()
        auth.stop()
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
