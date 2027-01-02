#!/usr/bin/env python3
"""How a node starts: what it asks the witnesses, the other node and its standby first, each status it leaves with, and what
it did to its directory by then (docs/AFR_RESTART_YIELD_BUILD_PLAN.md, docs/AFR_EMPTY_PRIMARY.md, docs/LEGACY_ROLE.md,
docs/MIGRATION_FAIL_CLOSED.md 4.3). The witnesses, the other node and the standby are made of bytes.

Usage: test_starts.py BUILD [CASE...]
"""
import fcntl
import glob
import hashlib
import os
import re
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

import test_fail_closed as fc
import test_primary_link as pl
import test_standby_link as sl
import test_witness_talk as wt
import witness_state
from ports import free_ports

BUILD = sys.argv[1]
NEVER_ALONE = ["--replica-timeout-ms", "0"]
running = []


class Node:
    """A primary's command line, and its standby's sockets."""

    def __init__(self, work, auth, shards=1):
        self.p = pl.Primary.__new__(pl.Primary)
        self.port, self.admin, self.at = free_ports(shards)[0], free_ports(1)[0], free_ports(shards)[0]
        self.p.at, self.dir, self.shards = self.at, f"{work}/d", shards
        self.links = [self.p.listen(s) for s in range(shards)]
        self.log = open(f"{work}/log", "a+")
        self.base = [f"{BUILD}/snc_server", "--shards", str(shards), "--port", str(self.port), "--admin-port",
                     str(self.admin), "--data-dir", self.dir, *auth.args]
        self.args = [*self.base, "--replica-of", f"127.0.0.1:{self.at}"]
        self.proc, self.from_ = None, 0

    def run(self, *flags, args=None, env=None):
        self.log.seek(0, 2)
        self.from_ = self.log.tell()
        env = dict(os.environ, **(env or {}))
        self.proc = subprocess.Popen([*(args or self.args), *flags], stdout=self.log, stderr=subprocess.STDOUT, env=env)
        running.append(self.proc)

    def text(self):
        """Since its last start."""
        with open(self.log.name) as f:
            f.seek(self.from_)
            return f.read()

    def leaves(self, status, why, *flags, **k):
        self.run(*flags, **k)
        got = self.proc.wait(30)
        assert got == status and re.search(why, self.text(), re.M), (got, status, why, self.text())

    def serves(self, *flags, **k):
        self.run(*flags, **k)
        fc.wait(lambda: self.status(), f"it serves {self.text()}")

    def status(self):
        assert self.proc.poll() is None, self.text()
        try:
            return dict(f.split("=") for f in (fc.ask(self.admin, "STATUS") or "").split())
        except OSError:
            return {}

    def kill(self):
        self.proc.kill()
        self.proc.wait()

    def born(self):
        """A space of its own with a few records."""
        self.serves(args=self.base)
        self.uuid = self.status()["uuid"]
        self.account = fc.create_here(self.port)
        for _ in range(4):
            fc.deposit(self.port, self.account, 1)
        self.leaves_last()

    def leaves_last(self):
        """Kills it; its last record's LSN and checksum."""
        p = self.p
        p.dir, p.shards, p.port, p.admin = self.dir, self.shards, self.port, self.admin
        end = pl.end_of_log(p)
        self.kill()
        return end, pl.crc_of(p, end)

    def stands_by(self, *answers):
        """Answers each shard's next Hello as told: (status, next LSN, checksum); None: not at all."""
        self.hellos, self.held = [], []
        for link in self.links:  # what the last start left behind
            link.settimeout(0)
            try:
                while True:
                    link.accept()[0].close()
            except BlockingIOError:
                link.settimeout(30)

        def one(link, answer):
            try:
                s, _ = link.accept()
            except OSError:
                return
            s.settimeout(10)
            self.hellos.append(pl.exactly(s, 64))
            if answer:
                status, next_lsn, crc = answer
                s.sendall(struct.pack("<8sIIQQ", sl.MAGIC, status, crc, next_lsn, 0))
            self.held.append(s)

        all = [threading.Thread(target=one, args=a, daemon=True) for a in zip(self.links, answers)]
        [t.start() for t in all]


def state(d):
    """Every file with its bytes; the lock and the times aside."""
    all = [f for f in glob.glob(f"{d}/**", recursive=True) if os.path.isfile(f)]
    return {f[len(d):]: hashlib.sha256(open(f, "rb").read()).hexdigest() for f in all}


def peer(said):
    """Another node's admin port that says this to each verb; None: it hangs up."""
    return wt.Witness(lambda line: said.get(line, "NO unknown request") if said is not None else None)


def health(role, uuid, term=0):
    return {"HEALTH": f"role={role} term={term} uuid={uuid} epoch=1"}


def appears(n, kept):
    """A primary that answers once another start has made that directory and runs in it."""
    held = []

    def says(line):
        if not held:
            shutil.copytree(kept, n.dir)
            held.append(os.open(n.dir, os.O_RDONLY))
            fcntl.flock(held[0], fcntl.LOCK_EX)
        return health("p", n.uuid, 7).get(line, "NO unknown request")

    return wt.Witness(says), held


def rejoins(other, seed=1):
    return ["--rejoin", f"{free_ports(1)[0]},127.0.0.1:{other.at},127.0.0.1:{seed}"]


def case_rejoin(work, auth):
    """Without witnesses the other node decides: only one that serves this very space as its primary moves this data."""
    n = Node(work, auth)
    silent = peer(None)
    usage = r"^--rejoin takes STANDBY_PORT,\[NAME@\]PEER_HOST:ADMIN,\[NAME@\]PEER_HOST:SEED$"
    for bad in ("", "1", "1,127.0.0.1:2", "0,127.0.0.1:2,127.0.0.1:3", "1,127.0.0.1,127.0.0.1:3", "1,127.0.0.1:2,:3",
                "1,127.0.0.1:2,127.0.0.1:99999", "x,127.0.0.1:2,127.0.0.1:3", "1,b_d%@127.0.0.1:2,127.0.0.1:3"):
        n.leaves(2, usage, *NEVER_ALONE, "--rejoin", bad)
    n.leaves(2, r"^--rejoin on a data directory with no space needs --space-uuid \(the space to rejoin\)$",
             *NEVER_ALONE, *rejoins(silent))
    assert not os.path.exists(n.dir)
    n.born()
    n.leaves(2, r"^--rejoin: --space-uuid is not this data directory's space$", *NEVER_ALONE, *rejoins(silent),
             "--space-uuid", "ab" * 16)
    foreign = "cd" * 16
    for said, what in [
        (None, "unreachable"),
        (health("s", n.uuid), "a standby"),
        (health("s", foreign), "a standby"),
        (health("f", n.uuid, 7), "not primary"),
        (health("m", n.uuid, 7), "not primary"),
        (health("p", foreign, 7), "not primary"),
        ({}, "unknown"),
        ({"STATUS": f"role=s uuid={n.uuid}"}, "a standby"),
    ]:
        n.serves(*NEVER_ALONE, *rejoins(peer(said)))
        assert f"rejoin: the other node is {what}; starting as primary\n" in n.text(), (what, n.text())
        assert n.status()["term"] == "0"
        n.kill()
    assert not glob.glob(f"{n.dir}.stale-*")
    was = state(n.dir)
    held = os.open(n.dir, os.O_RDONLY)
    fcntl.flock(held, fcntl.LOCK_EX)
    n.leaves(1, r"data directory \S+ is in use by another engine \(its lock is held\)$", *NEVER_ALONE,
             *rejoins(peer(health("p", n.uuid, 7))))
    assert state(n.dir) == was and not glob.glob(f"{n.dir}.stale-*")
    os.close(held)
    kept = f"{work}/kept"
    os.rename(n.dir, kept)
    other, held = appears(n, kept)
    n.leaves(1, r"^rejoin: data directory \S+ appeared while the other node was asked; not starting$", *NEVER_ALONE,
             *rejoins(other), "--space-uuid", n.uuid)
    assert held and state(n.dir) == was and not glob.glob(f"{n.dir}.stale-*")
    os.close(held[0])
    shutil.rmtree(kept)
    for i, said in enumerate([health("n", n.uuid, 7), {"STATUS": f"role=p uuid={n.uuid} term=0"}]):
        n.leaves(2, r"^--resume-single-copy: the other node is primary at term [07], so this one would rejoin as its "
                 r"standby; refused before anything moves$", *NEVER_ALONE, *rejoins(peer(said)), "--resume-single-copy", "0")
        assert state(n.dir) == was
        with socket.create_server(("127.0.0.1", 0)) as seed:
            seed.settimeout(10)
            at = seed.getsockname()[1]
            n.run(*NEVER_ALONE, *rejoins(peer(said), at))
            s, _ = seed.accept()
            with s:
                assert bytes.fromhex(n.uuid) in s.recv(4096), "it asks for this space"
        fc.wait(lambda: f"rejoin: starting as its standby, seeded from 127.0.0.1:{at}\n" in n.text(), n.text())
        aside, = glob.glob(f"{n.dir}.stale-*")
        assert f"rejoin: the other node is primary; old data moved to {aside}\n" in n.text()
        assert state(aside) == was
        fc.wait(lambda: os.path.exists(f"{n.dir}/role"), n.text())
        assert open(f"{n.dir}/role").read() == "standby\n" and not os.path.exists(f"{n.dir}/superblock.a")
        n.kill()
        shutil.rmtree(n.dir)
        os.rename(aside, n.dir)


def case_named(work, auth):
    """With witnesses their record decides, never the other node's silence (rule RJ), and nothing is moved unless both agree."""
    n = Node(work, auth)
    r = wt.Record()
    w = wt.Witness(r)
    flags = ["--witness", f"127.0.0.1:{w.at}"]
    space = "ab" * 16
    r.space = space
    n.leaves(12, r"^restart: the witnesses name this node primary at term 0, but its data directory has no superblock \(a "
             r"lost or unmounted disk\?\); not starting\. The standby may hold the only copy: do not clear or reseed it\. See "
             r'docs/REPLICATION\.md, "Emptied primary"$', *flags, *rejoins(peer(health("p", space))), "--space-uuid", space)
    assert not os.path.exists(n.dir)
    n.born()
    r.space, was = n.uuid, state(n.dir)
    r.term = 3
    n.leaves(7, r"^rejoin: the witnesses name this node primary at term 3, this directory is at term 0: a decided promotion "
             r"with no proof in this process; not starting\. Start it with --standby, then PROMOTE FORCE 3 on its admin port "
             r"\(possible loss of acknowledged writes\)$", *flags, *rejoins(peer(health("p", n.uuid, 3))))
    r.term = 0
    n.leaves(6, r"^rejoin: the witnesses name this node primary at term 0, and the other node is primary at term 0; not "
             "starting$", *flags, *rejoins(peer(health("p", n.uuid))))
    r.primary, r.term = 1, 4
    for said, what in [(None, "unreachable"), (health("s", n.uuid, 4), "a standby"),
                       (health("p", n.uuid, 3), "primary at term 3"), (health("p", space, 4), "not primary"), ({}, "unknown")]:
        n.leaves(6, f"^rejoin: the witnesses name the other node primary at term 4, and the other node is {what}; not "
                 "starting$", *flags, *rejoins(peer(said)))
    n.leaves(6, r"^restart: the witnesses name the other node primary at term 4, this directory is at term 0; not starting "
             r"\(start it with --rejoin\)$", *flags)
    r.term = 0
    n.leaves(6, r"^restart: the witnesses name the other node primary at term 0, this directory is at term 0; not starting "
             r"\(start it with --rejoin\)$", *flags)
    r.primary, r.term = 0, 4
    n.leaves(6, r"^restart: the witnesses name this node primary at term 4, this directory is at term 0; not starting \(start "
             r"it with --rejoin\)$", *flags)
    for says, why in [("NO", "no witness majority answered"), ("SLOT 1 x", "no witness majority answered"),
                      ("NO ambiguous identity", rf"ambiguous identity: witness 127\.0\.0\.1:{w.at} dials neither or both of its "
                       r"nodes at this node's admin endpoint \(--admin-endpoint\)")]:
        r.instead = {"SLOT": says}
        n.leaves(5, f"^rejoin: {why}; not starting$", *flags, *rejoins(peer(None)))
        n.leaves(5, f"^restart: {why}; not starting$", *flags)
    r.instead = {}
    assert state(n.dir) == was and not glob.glob(f"{n.dir}.stale-*")
    r.primary = 1
    n.run(*flags, *rejoins(peer(health("p", n.uuid, 4)), 9))
    fc.wait(lambda: "rejoin: starting as its standby, seeded from 127.0.0.1:9\n" in n.text(), n.text())
    assert [state(d) for d in glob.glob(f"{n.dir}.stale-*")] == [was]


def case_empty(work, auth):
    """Without --control an empty directory starts though no witness answers; with --rejoin it asks them first."""
    n = Node(work, auth)
    w, admin, seed = free_ports(3)
    flags = ["--witness", f"127.0.0.1:{w}"]
    n.leaves(5, r"majority", *flags, "--space-uuid", "ab" * 16, "--rejoin", f"{n.at},127.0.0.1:{admin},127.0.0.1:{seed}")
    assert not os.path.exists(n.dir), os.listdir(n.dir)
    n.serves(*flags)
    assert n.status()["uuid"] != "ab" * 16 and os.path.exists(f"{n.dir}/superblock.a"), n.text()


def case_restart(work, auth):
    """A primary asks its standby before it serves: only one that holds no more, and the same, lets it (Y1)."""
    n = Node(work, auth)
    n.born()
    n.serves(args=n.base)
    end, crc = n.leaves_last()
    r = wt.Record()
    r.space, r.primary, r.term = n.uuid, 0, 0
    def says(line):
        said = r(line)
        if line.startswith("NOTREADY"):
            r.instead = {**r.instead, "SLOT": None}  # what it has on record is enough to serve
        return said

    w = wt.Witness(says)
    flags = ["--witness", f"127.0.0.1:{w.at}"]
    asked = lambda: [l for l in w.lines() if l.startswith("NOTREADY")]
    for how, why in (("fail", r"^restart: cannot read the superblock \(debug: first read fails\); not starting$"),
                     ("none", r"a superblock appeared after the restart checks found none; not checked against the standby$")):
        n.leaves(1, why, *flags, "--debug-admin", env={"SNC_DEBUG_SB_FIRST_READ": how})
    n.stands_by(None)
    n.leaves(11, r"^restart: the standby did not answer on 1 of 1 shards: not serving \(never on a timeout\); the supervisor "
             "retries$", *flags)
    n.stands_by((0, end + 2, 1))
    ahead = rf"^restart: standby ahead on shard 0 at LSN {end + 1} \(standby {end + 1}\): yielding to it"
    n.leaves(9, ahead + "$", *flags)
    n.stands_by((0, end + 2, 1))
    n.leaves(9, ahead + r" \(--resume-single-copy refused\)$", *flags, "--resume-single-copy", "0")
    assert not asked() and not os.path.exists(f"{n.dir}/ha-hold")
    for answer, why in [
        ((4, 1, 0), r"shard 0 standby refused this primary \(status 4\)"),
        ((0, end + 1, 0), rf"shard 0 standby's record {end} is unverified \(unknown crc\)"),
        ((0, end + 1, crc ^ 1), f"shard 0 record {end} differs from the standby's"),
    ]:
        w.asked.clear()
        r.instead = {}
        n.stands_by(answer)
        n.leaves(10, rf"^restart: conflict with the standby \({why}\): held \({re.escape(n.dir)}/ha-hold\); recording NOT READY$",
                 *flags, *(["--resume-single-copy", "0"] if answer[0] else []))
        assert re.fullmatch(f"conflict with the standby: {why}\n", open(f"{n.dir}/ha-hold").read())
        assert asked() == [f"NOTREADY {n.uuid} 0 after={r.version - 1}"], asked()
        assert f"restart: NOT READY: OK v={r.version}\n" in n.text()
        n.leaves(8, rf"^ha-hold: {re.escape(n.dir)}/ha-hold is present \(this node held for a conflict with its standby\); not "
                 "starting until an operator removes it$", *flags, *rejoins(peer(None)))
        os.remove(f"{n.dir}/ha-hold")
    r.instead = {"NOTREADY": "NO term 0 was replaced by 1"}
    n.stands_by((0, end + 1, crc))
    n.leaves(6, r"^restart: NOT READY not recorded \(NO term 0 was replaced by 1\); not starting$", *flags)
    r.instead = {"NOTREADY": "NO"}
    n.stands_by((0, end + 1, crc))
    n.leaves(5, r"^restart: NOT READY not recorded \(NO\); not starting$", *flags)
    r.instead = {}
    r.lose = {"NOTREADY"}
    n.stands_by((0, end + 1, crc))
    n.leaves(5, r"^restart: NOT READY not recorded \(no witness answered\); not starting$", *flags)
    r.lose = set()
    # A standby with less, or without anything, is brought up once it serves; what it asks for is on record before.
    for answer in [(0, end + 1, crc), (0, 1, 0), (0, end, pl.crc_of(n.p, end - 1))]:
        w.asked.clear()
        r.not_ready, r.instead = False, {}
        n.stands_by(answer)
        n.serves(*flags)
        assert fc.request_once(n.port, 1, fc.OP_GET_BALANCE, fc.oid_bytes(n.account), b"", 5)[0] == fc.OK, "it answers under NOT READY"
        assert f"witness: recorded NOT READY (this primary started) at v={r.version}\n" in n.text(), n.text()
        time.sleep(0.3)
        assert len(asked()) == 1 and asked()[0].endswith(f" after={r.version - 1}") and r.not_ready, asked()
        hello = struct.unpack("<8s16sHHIQ16sQ", n.hellos[0])
        assert (hello[1].hex(), hello[2], hello[3], hello[5]) == (n.uuid, 0, 1, 0), hello
        end, crc = n.leaves_last()
    # No record of the group yet: it asks its standby, and tells the witnesses nothing first.
    r.space, r.instead = None, {}
    sl.store_term(n.dir, 5)
    for other in ([], rejoins(peer(None))):
        n.stands_by(None)
        n.leaves(11, "^restart: the standby did not answer", *flags, *other)
        assert not other or "rejoin: the other node is unreachable; starting as primary\n" in n.text(), n.text()


def case_resume(work, auth):
    """An operator may have a primary serve alone, at its term only, and never over a standby that says otherwise."""
    n = Node(work, auth, shards=2)
    n.born()
    for bad in ("", "x", "-1", "+1", " 1", "1x", str(2**64 - 1), str(2**64)):
        n.leaves(2, rf"^--resume-single-copy takes a term \(a whole unsigned number\), not '{re.escape(bad)}'$",
                 "--resume-single-copy", bad)
    needs = (r"^--resume-single-copy: needs a primary's directory with --replica-of and --witness, named by the witnesses' "
             "record; refused$")
    n.leaves(2, needs, *NEVER_ALONE, "--resume-single-copy", "0")
    r = wt.Record()
    flags = ["--witness", f"127.0.0.1:{wt.Witness(r).at}"]
    n.leaves(2, "^--resume-single-copy: the witnesses have no record naming this node primary; refused$", *flags,
             "--resume-single-copy", "0")
    r.space = n.uuid
    n.leaves(2, r"^--resume-single-copy 1: the witnesses name this node primary at term 0, this directory's term; refused$",
             *flags, "--resume-single-copy", "1")
    n.leaves(2, needs, *flags, "--resume-single-copy", "0", args=[*n.args, "--data-dir", f"{work}/new"])
    n.stands_by(None, (0, 1, 0))
    n.serves(*flags, "--resume-single-copy", "0")
    assert ("restart: --resume-single-copy with the standby unanswered on 1 of 2 shards and behind or equal on the rest: "
            "serving as a single copy; acknowledged writes may be lost (G-35)\n") in n.text(), n.text()
    n.kill()
    # A hold is the witnesses' matter.
    open(f"{n.dir}/ha-hold", "w").write("x")
    n.serves(*NEVER_ALONE)


def case_endpoint(work, auth):
    """A standby that most witnesses would not find at its endpoint does not start (N-1)."""
    n = Node(work, auth)
    ends = [free_ports(1)[0], *["--standby", str(free_ports(1)[0]), "--space-uuid", "ab" * 16]][1:]
    no, slot = "NO ambiguous identity", "SLOT 5 - 0 0 1 0 127.0.0.1:1 127.0.0.1:2"
    for says, good in [((no,), False), ((no, slot, None), False), ((no, slot, slot), True), ((None, None, None), True),
                       ((no, no, slot), False)]:
        w = [wt.Witness(lambda line, a=a: a if line.startswith("SLOT") else "NO") for a in says]
        flags = ["--witness", ",".join(f"127.0.0.1:{x.at}" for x in w), *ends]
        if good:
            n.serves(*flags)
            assert n.status()["role"] == "s"
            n.kill()
        else:
            n.leaves(5, f"^snc_server: ambiguous identity: {says.count(no)} of {len(says)} witnesses dial neither or both of "
                     r"their nodes at this node's admin endpoint \(--admin-endpoint\); not starting$", *flags)


def flags_of(d, clear):
    """The superblock's flags; `clear`: as from before there were any."""
    seen = {}
    for name in ("superblock.a", "superblock.b"):
        with open(f"{d}/{name}", "r+b") as f:
            for at in (0, fc.SB_SPACING):
                f.seek(at)
                b = bytearray(f.read(fc.SB_SLOT))
                if b[:8] != b"SNCSUPR1":
                    continue
                seen[struct.unpack_from("<Q", b, 16)[0]] = struct.unpack_from("<H", b, 10)[0]
                if clear:
                    b[10:12] = bytes(2)
                    b[12:16] = bytes(4)
                    b[12:16] = struct.pack("<I", fc.crc32c(bytes(b)))
                    f.seek(at)
                    f.write(b)
    return seen


def case_takeover(work, auth):
    """A standby's directory starts as a primary's only if a primary proved it the lease authority, and says so."""
    s = sl.Standby(work, auth)
    n = Node(work, auth)
    s.kill()
    kept = f"{work}/kept"
    unproven = (r"^snc_server: not started: this data directory may hold a standby's records and never verified its lease "
                "authority with a primary: it does not start as a primary$")
    n.leaves(1, unproven, args=n.base)
    s.start()
    link, _ = s.connect()
    account = sl.oid(1, 5)
    link.sendall(sl.frame(sl.record(1, sl.CREATE, target=account), sl.record(2, version=2, target=account), first=1, last=2))
    sl.acked(link, 2)
    s.kill()
    shutil.copytree(n.dir, kept)
    role = f"{n.dir}/role"
    for name, harm in [("standby", None), ("malformed", lambda: open(role, "w").write("primary")),
                       ("missing", lambda: os.remove(role))]:
        shutil.rmtree(n.dir)
        shutil.copytree(kept, n.dir)
        if harm:
            harm()
        for proof in (False, True):
            if not proof:
                os.rename(f"{n.dir}/lease_authority", f"{work}/proof")
                n.leaves(1, unproven, args=n.base)
                os.rename(f"{work}/proof", f"{n.dir}/lease_authority")
        t = time.monotonic()
        n.serves(args=n.base)
        assert time.monotonic() - t > 0.9, "whoever led it may let it serve for a second"
        assert f"snc: data directory role {name}: start barrier before serving\n" in n.text(), n.text()
        assert "snc: start barrier done: serving as a primary\n" in n.text() and open(role).read() == "primary\n"
        st = n.status()
        assert (st["role"], st["term"], st["uuid"]) == ("n", "0", sl.UUID.hex()), st
        assert int(st["leases"].split("-")[0]) >= 1 << 32, st
        assert sl.balance(n.port, account) == (fc.OK, 2)
        n.kill()
        n.serves(args=n.base)
        assert "barrier" not in n.text(), "only once"
        n.kill()
    shutil.rmtree(n.dir)
    shutil.copytree(kept, n.dir)
    with open(f"{n.dir}/superblock.b", "r+b") as f:
        f.write(bytes(fc.SB_SPACING + fc.SB_SLOT))
    n.leaves(1, r"^snc_server: not started: a superblock copy in \S+ is missing or damaged, and a first lease block needs both "
             r"\(AD-2\)", args=n.base)
    shutil.rmtree(n.dir)
    shutil.copytree(kept, n.dir)
    other = witness_state.Authority(BUILD, work)
    try:
        base = [dict(zip(auth.args, other.args)).get(a, a) for a in n.base]
        n.leaves(1, "the lease authority is not the one this directory took blocks from", args=base)
        # Nor one that a primary proved since this directory took blocks.
        n.serves(args=n.base)
        n.kill()
        shutil.copy(f"{kept}/role", role)
        with open(f"{n.dir}/lease_authority", "r+b") as f:
            proof = f.read(8) + struct.pack("<Q", int(other.args[-1], 16))
            f.seek(0)
            f.write(proof + struct.pack("<I", fc.crc32c(proof)))
        n.leaves(1, "the lease authority is not the one this directory took blocks from", args=base)
    finally:
        other.stop()


def case_adopt(work, auth):
    """A directory from before roles is a primary's or a standby's once the operator says which, and nothing speaks against."""
    n = Node(work, auth)
    new = "snc_server: not started: --adopt-role: "
    n.leaves(2, "^--adopt-role takes primary or standby$", "--adopt-role", "x", args=n.base)
    standby = ["--standby", str(free_ports(1)[0])]
    n.leaves(1, rf"^{new}\S+ has no superblock \(nothing to adopt\)$", "--adopt-role", "primary", args=n.base)
    n.born()
    n.serves("--adopt-role", "primary", args=n.base)  # what it is on record as
    assert "barrier" not in n.text()
    n.kill()
    n.leaves(1, "^snc_server: not started: --adopt-role primary contradicts --standby$", *standby, "--adopt-role", "primary",
             args=n.base)
    n.leaves(1, r"^snc_server: not started: --adopt-role standby needs --standby \(it adopts the directory to run as a "
             r"standby\)$", "--adopt-role", "standby", args=n.base)
    n.leaves(1, r"^snc_server: not started: --adopt-role standby: data directory \S+ already has role primary \(a recorded role "
             r"is never overridden\)$", *standby, "--adopt-role", "standby", args=n.base)
    kept = f"{work}/tracked"
    shutil.copytree(n.dir, kept)
    assert set(flags_of(n.dir, clear=True).values()) == {1}
    n.leaves(1, r"already has role primary \(a recorded role is never overridden\)$", *standby, "--adopt-role", "standby",
             args=n.base)
    shutil.rmtree(n.dir)
    os.rename(kept, n.dir)
    os.remove(f"{n.dir}/role")
    n.leaves(1, r"already has role missing \(a recorded role is never overridden\)$", "--adopt-role", "primary", args=n.base)
    assert set(flags_of(n.dir, clear=True).values()) == {1}
    was = state(n.dir)
    n.leaves(1, r"^snc_server: not started: legacy data directory \S+: no role file and no role tracking \(written by a binary "
             r"from before role files\), so it may hold a standby's prefix and does not start as a primary\. Start it once with "
             r"--standby \[--adopt-role standby\] if it is a standby's, or with --adopt-role primary if it is its group's "
             r"primary's own disk \(checked against the group's other members, then started through the start barrier\)$",
             args=n.base)
    sl.store_term(n.dir, 5)
    was = state(n.dir)
    for said, why in [
        (None, r"did not answer; it may be the primary \(refused until it answers\)"),
        ({}, r"did not answer; it may be the primary \(refused until it answers\)"),
        ({"HEALTH": "role=s term=5"}, "gave an unreadable answer: role=s term=5"),
        (health("p", n.uuid, 1), r"is serving as primary or promoting \(role p\) of this space"),
        (health("n", n.uuid, 1), r"is serving as primary or promoting \(role n\) of this space"),
        (health("m", n.uuid, 1), r"is serving as primary or promoting \(role m\) of this space"),
        (health("f", n.uuid, 5), r"was this space's primary at term 5 \(fenced\), not older than this directory's 5"),
        (health("s", n.uuid, 6), r"is at term 6, newer than this directory's 5 \(this directory is stale\)"),
    ]:
        other = peer(said)
        n.leaves(1, rf"^snc_server: not started: --adopt-role primary: group member 127\.0\.0\.1:{other.at} {why}$",
                 "--adopt-role", "primary", *rejoins(other), args=n.base)
        assert state(n.dir) == was, why
    kept = f"{work}/kept"
    shutil.copytree(n.dir, kept)
    other = None
    for said, line in [
        (health("s", n.uuid, 5), "adopt: group member AT is role s at term 5 (not newer)\n"),
        (health("f", n.uuid, 4), "adopt: group member AT is role f at term 4 (not newer)\n"),
        (health("p", "cd" * 16, 9), f"adopt: group member AT holds another space ({'cd' * 16}); not evidence either way\n"),
        (0, "adopt: WARNING: no other group member is known to ask (no --control placement naming one, no --rejoin): adopting "
            "as a primary's on the operator's word alone\n"),
    ]:
        other = said and peer(said)
        n.serves("--adopt-role", "primary", *(rejoins(other) if other else []), args=n.base)
        assert (line.replace("AT", f"127.0.0.1:{other.at}") if other else line) in n.text(), n.text()
        for l in ("legacy data directory adopted as a primary's; start barrier before serving",
                  "data directory role missing: start barrier before serving", "start barrier done: serving as a primary"):
            assert f"snc: {l}\n" in n.text(), n.text()
        assert fc.balance(n.port, n.account)[0] == fc.OK
        n.kill()
        assert open(f"{n.dir}/role").read() == "primary\n" and flags_of(n.dir, clear=False)
        flags = flags_of(n.dir, clear=False)
        assert flags[max(flags)] == 1, flags
        n.serves(args=n.base)
        n.kill()
        shutil.rmtree(n.dir)
        shutil.copytree(kept, n.dir)
    n.serves(*standby, "--adopt-role", "standby", args=n.base)
    assert n.status()["role"] == "s" and open(f"{n.dir}/role").read() == "standby\n"
    n.kill()
    flags = flags_of(n.dir, clear=False)
    assert flags[max(flags)] == 1, flags


def main():
    names = sys.argv[2:] or [k[5:] for k in globals() if k.startswith("case_")]
    for name in names:
        case = globals()[f"case_{name}"]
        work = tempfile.mkdtemp(prefix="snc-starts-")
        auth = witness_state.Authority(BUILD, work)
        try:
            fc.in_time(case, work, auth)
            print(f"{name}: {case.__doc__.splitlines()[0]}", flush=True)
        finally:
            for p in running:
                p.kill()
                p.wait()
            running.clear()
            while sl.nodes:
                sl.nodes.pop().kill()
            auth.stop()
            shutil.rmtree(work)


if __name__ == "__main__":
    main()
