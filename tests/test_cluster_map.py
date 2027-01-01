#!/usr/bin/env python3
"""What a node of a cluster answers by its placement map, the same on snc_server and snc_rs_server. Group 1 is only in
the map: nothing of it runs.

  listed   --cluster: what CLUSTER says of the groups and their members, and where each slot's requests are sent
  orders   a slot goes to the other group: what has run is still answered by its number, all else is sent there; new
           objects get slots that are still here; a transfer to there is accepted and waits
  arrived  a slot that came with a move this node never saw: E_MIGRATING, counted as unproven
  kept     the map outlives a restart without the control plane; an older map and another cluster's are not taken
  none     a shard without a slot has the other make its objects and keeps sessions of its own, and a group without one
           refuses creates (D-30)
  unkept   a map that cannot be written, or not for good, is not gone by either (D-32)
  rival    a second start on the directory changes nothing there, and an unreadable file is not taken for none (D-32)

  before   what comes before "another group's": a standby's refusal, and of a create or a delete that of a full shard
  refused  flags and files that do not go with a cluster, each by name and before anything is written
  words    what the other refusals of a cluster's start say, and whose answer of several control members counts
  adopt    --adopt-role primary with --control: refused while another member of the group is or may be the primary

Usage: test_cluster_map.py BUILD_DIR [CASE ...]"""
import collections
import contextlib
import os
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import types

ONLY = sys.argv[2:]
sys.argv = sys.argv[:2]
import test_fail_closed as fc  # noqa: E402
import test_retry_refund as rr  # noqa: E402
import witness_state  # noqa: E402
from test_standby_link import slot  # noqa: E402
from ports import free_ports  # noqa: E402

BUILD = os.path.abspath(sys.argv[1])
CLUSTER = 5
LOST, OVERLOADED, STANDBY, REPLAYED_OLD, NOT_OWNER, MOVED, MIGRATING = 1, 9, 11, 13, 14, 16, 18
OURS, OTHER, SPACE = "ab" * 16, "cd" * 16, "11" * 16


class Node:
    """Node 1 of OURS, group 0 with two shards."""

    def __init__(self, work, name):
        self.dir, self.log = f"{work}/{name}", f"{work}/{name}.log"
        self.w, self.admin, self.link, self.base = free_ports(4, span=2)
        self.state = f"{work}/{name}.w"
        self.witness = self.p = None
        self.up_witness(new=True)
        self.version, self.control = 0, self.w

    def up_witness(self, new=False):
        self.witness = subprocess.Popen([f"{BUILD}/snc_witness", "--port", str(self.w), "--state", self.state, "--id", "0",
                                         "--peers", f"127.0.0.1:{self.w}"] + ["--new-state", "1"] * new,
                                        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        fc.wait(lambda: fc.ask(self.w, "LEASES ID"), "the witness")

    def map(self, epoch, runs, cluster=OURS, arrived="", peer=None):
        """A map that gives slots to groups as `runs` says, chosen by the control plane."""
        text = (f"{'v2' if arrived else 'v1'} cluster={cluster} epoch={epoch} nodes=1@127.0.0.1:{self.admin},2@127.0.0.1:1"
                + (f",3@127.0.0.1:{peer}" if peer is not None else "") +
                f" groups=2/{SPACE}/1:{self.link}:{self.base}{'+3:7000:7001' if peer is not None else ''}"
                f",2/{'22' * 16}/2:7002:7003 slots={runs}"
                + (f" arrived={arrived}" if arrived else ""))
        said = fc.ask(self.w, f"PLACEMENT CAS {self.version} {text}" if self.version else f"PLACEMENT INIT {text}", 10)
        assert said == "OK", said
        self.version += 1

    def adopt(self, epoch, runs, **more):
        self.map(epoch, runs, **more)
        self.at(epoch)

    def at(self, epoch):
        fc.wait(lambda: f" epoch={epoch} " in (fc.ask(self.admin, "HEALTH") or ""), f"epoch {epoch} adopted")

    def start(self, *more):
        self.authority = ["--lease-authority", witness_state.authority_id(BUILD, self.w)]
        args = ["--control", f"127.0.0.1:{self.control}", "--node-id", "1", "--data-dir", self.dir, "--admin-port",
                str(self.admin), *self.authority, *more]
        at = os.path.getsize(self.log) if os.path.exists(self.log) else 0
        self.p = subprocess.Popen([f"{BUILD}/snc_server", *args], stdout=open(self.log, "a"), stderr=subprocess.STDOUT)
        fc.wait(lambda: fc.ask(self.admin, "HEALTH"), "the node", timeout=40)
        with open(self.log) as f:
            f.seek(at)
            return f.read()

    def client(self, shard=0):
        return rr.Client(self.base + shard)

    def status(self):
        return dict(kv.split("=") for kv in fc.ask(self.admin, "STATUS").split())

    def stop(self, sig=signal.SIGTERM):
        if self.p and self.p.poll() is None:
            self.p.send_signal(sig)
            rc = self.p.wait(30)
            assert sig == signal.SIGKILL or rc == 0, rc

    def end(self):
        for p in (self.p, self.witness):
            if p and p.poll() is None:
                p.kill()
                p.wait()


def without(slots):
    """The runs of a map that gives these slots to group 1 and the rest to group 0."""
    out, at = [], 0
    for s in sorted(slots):
        out += [f"0*{s - at}"] * (s > at) + ["1*1"]
        at = s + 1
    return ",".join(out + [f"0*{4096 - at}"] * (at < 4096))


def go(epoch, group=1):
    return struct.pack("<QB7x", epoch, group)


def listed(work):
    a, b, link, link2, admin = free_ports(5, span=2)
    del admin
    auth = witness_state.Authority(BUILD, work)
    p = None
    try:
        long = "h" * 70
        p = subprocess.Popen([f"{BUILD}/snc_server", "--port", str(a), "--cluster",
                              f"127.0.0.1:{link}:2|other.example: {link2}x:+2:{b}.5,{long}:9:6:10", "--group", "0", "--member", "0",
                              "--links-generation-file", f"{work}/gen", *auth.args], stdout=subprocess.PIPE, text=True)
        line = next(x for x in p.stdout if x.startswith("cluster: "))
        crc, = re.search(r"map crc (\w+), placement epoch 1\)", line).groups()
        assert line.startswith(f"cluster: group 0 of 2 (member 0), slots 0-1023, node links on ports {link}-{link + 1} while"), line
        for s in (0, 1):
            c = rr.Client(a + s)
            r = c.ask(CLUSTER)
            assert r[0] == 0 and len(r[5]) == 24 + 4096 + 3 * 72, (r[0], len(r[5]))
            body = r[5]
            assert struct.unpack_from("<IHHQH6x", body) == (int(crc, 16), 2, 0, 1, 3)
            assert body[24:24 + 4096] == b"\0" * 1024 + b"\1" * 3072
            got = [struct.unpack_from("<64sHHHH", body, 24 + 4096 + 72 * i) for i in range(3)]
            want = [(b"127.0.0.1", a, 2, 0, 0), (b"other.example", b, 2, 0, 0), (long[:63].encode(), 10, 6, 1, 0)]
            assert [(g[0].rstrip(b"\0"), *g[1:]) for g in got] == want, got
        # A create is never near nothing: each one's own shard has a slot of this group.
        mine = [rr.Client(a + s).create(100) for s in (0, 1) for _ in range(40)]
        assert all(slot(i) < 1024 for i in mine)
        # Most IDs made up at random are another group's, and both shards say so.
        far = [os.urandom(16) for _ in range(60)]
        for s in (0, 1):
            c = rr.Client(a + s)
            for i in far:
                want = (MOVED, go(1)) if slot(i) >= 1024 else (LOST, b"")
                for what in ((rr.EXEC, rr.BALANCE, i), (rr.EXEC, rr.DEPOSIT, i, rr.amount(1)), (rr.DELETE, 0, i)):
                    r = c.ask(*what)
                    assert (r[0], r[5]) == want and r[3] == i, (what, r, want)
                r = c.ask(rr.CREATE, rr.ACCOUNT, i, rr.account(1))
                if want[0] == MOVED:
                    assert (r[0], r[3], r[5]) == (MOVED, bytes(16), go(1)), r
                else:
                    assert r[0] == 0 and slot(r[3]) == slot(i), r
    finally:
        if p:
            p.kill()
            p.wait()
        auth.stop()


def orders(work, n):
    n.map(1, "0*4096")
    n.start()
    c = n.client()
    x, near = c.create(1000), c.create(1000)
    while slot(near) % 2 == slot(x) % 2 or slot(near) == slot(x):
        near = n.client(1).create(1000)
    sid = c.ask(rr.OPEN)[3]
    while slot(sid) in (slot(x), slot(near)):
        sid = c.ask(rr.OPEN)[3]

    def seq(port, k, kind, what, target, body):
        return n.client(port).ask(kind, what, target, sid + struct.pack("<Q", k) + body, rr.SEQUENCED)

    home = slot(sid) % 2  # where the session's requests are answered
    here = x if slot(x) % 2 == home else near
    dep = (rr.EXEC, rr.DEPOSIT, here, rr.amount(5))
    assert seq(home, 1, *dep)[0] == 0
    make = (rr.CREATE, rr.ACCOUNT, here, rr.account(7))
    made = seq(home, 2, *make)
    assert made[0] == 0 and slot(made[3]) == slot(here), made
    rest = c.create(1000)
    while slot(rest) in (slot(here), slot(sid)):
        rest = c.create(1000)
    had = int(fc.ask(n.admin, "AUDIT").split()[1])
    n.adopt(2, without({slot(here)}))
    gone = go(2)
    for s in (0, 1):
        r = n.client(s).ask(rr.EXEC, rr.BALANCE, here)
        assert (r[0], r[3], r[5]) == (MOVED, here, gone), r
        r = n.client(s).ask(rr.DELETE, 0, here)
        assert (r[0], r[3], r[5]) == (MOVED, here, gone), r
        r = n.client(s).ask(rr.CREATE, rr.ACCOUNT, here, rr.account(1))
        assert (r[0], r[3], r[5]) == (MOVED, bytes(16), gone), r
    r = seq(home, 2, *make)
    assert (r[0], r[2] & 4, r[3]) == (0, 4, made[3]), r  # it ran before the slot went
    r = seq(home, 1, *dep)
    assert r[0] == REPLAYED_OLD and r[2] & 4, r
    for k in (3, 4):
        r = seq(home, 3, *(dep if k == 3 else make))  # refused, so its number is still free
        assert (r[0], r[2] & 4, r[3], r[5]) == (MOVED, 0, here if k == 3 else bytes(16), gone), r
    r = seq(1 - home, 3, *make)
    assert (r[0], r[3], r[5]) == (MOVED, bytes(16), gone), r
    assert all(slot(n.client(s).create(1)) != slot(here) for s in (0, 1) for _ in range(20))
    r = c.ask(rr.EXEC, rr.TRANSFER, rest, here + rr.amount(100))
    assert r[0] == 0, r
    assert c.balance(rest) == 900
    accounts, _, still, epoch = fc.ask(n.admin, "AUDIT").split()[1:5]
    assert (int(accounts), still, epoch) == (had - 2 + 40, "1", "2"), (had, accounts, still, epoch)
    n.stop(signal.SIGKILL)
    n.start()
    c = n.client()
    assert c.balance(rest) == 900 and c.ask(rr.EXEC, rr.BALANCE, here)[0] == MOVED
    r = seq(home, 2, *make)
    assert (r[0], r[2] & 4, r[3]) == (0, 4, made[3]), r
    n.stop()


def arrived(work, n):
    n.map(1, "0*4096")
    n.start()
    c = n.client()
    x = c.create(1000)
    s = slot(x)
    n.adopt(2, without({s}))
    assert c.ask(rr.EXEC, rr.BALANCE, x)[0] == MOVED
    n.adopt(3, "0*4096", arrived=f"{s}:77:3")
    for when in ("adopted", "restarted"):
        r = n.client().ask(rr.EXEC, rr.BALANCE, x)
        assert (r[0], r[3], r[5]) == (MIGRATING, x, go(3, 0)), (when, r)
        r = n.client().ask(rr.CREATE, rr.ACCOUNT, x, rr.account(1))
        assert (r[0], r[3], r[5]) == (MIGRATING, bytes(16), go(3, 0)), (when, r)
        st = n.status()
        assert (st["unproven"], st["epoch"]) == ("1", "3"), (when, st)
        assert all(slot(n.client(p).create(1)) != s for p in (0, 1) for _ in range(20))
        if when == "adopted":
            n.stop(signal.SIGKILL)
            n.start()
    n.stop()


def kept(work, n):
    n.map(5, "0*4096")
    assert "control: node 1, group 0 member 0, placement epoch 5\n" in n.start()
    x = n.client().create(1000)
    for epoch, cluster in ((6, OTHER), (4, OURS)):
        n.map(epoch, without({slot(x)}), cluster=cluster)
        time.sleep(2.5)
        assert " epoch=5 " in fc.ask(n.admin, "HEALTH") and " epoch=5 " in open(f"{n.dir}/placement").read(), epoch
        assert n.client().balance(x) == 1000
    n.adopt(7, without({slot(x)}))
    assert "epoch=7" in open(f"{n.dir}/placement").read()
    with open(n.log) as f:
        assert "snc: placement epoch 7 adopted (was 5)" in f.read()
    n.stop()
    files = {f: open(f"{n.dir}/{f}").read() for f in ("node", "placement")}
    assert files["node"] == "1\n" and files["placement"].startswith("v1 cluster=" + OURS + " epoch=7 ")
    # Another control plane, which has no map for this node's cluster, gives it leases.
    n.map(8, "0*4096", cluster=OTHER)
    for what, why in (("it serves another cluster", "the control plane serves another cluster than the stored map's"),
                      ("its map is older", "the stored map is newer than the control plane's")):
        r = subprocess.run([f"{BUILD}/snc_server", "--control", f"127.0.0.1:{n.w}", "--node-id", "1", "--data-dir", n.dir,
                            *n.authority], capture_output=True, text=True, timeout=30)
        assert (r.returncode, r.stderr) == (1, f"control: {why}\n"), (what, r)
        n.map(6, "0*4096")
    assert {f: open(f"{n.dir}/{f}").read() for f in files} == files
    n.stop()


def none(work, n):
    n.map(1, "1*4096")
    n.start()
    for s in (0, 1):
        r = n.client(s).ask(rr.CREATE, rr.ACCOUNT, bytes(16), rr.account(1))
        assert (r[0], r[3], r[5]) == (MOVED, bytes(16), go(1)), r
        sid = opened(n, s)
        r = n.client(s).ask(rr.CREATE, rr.ACCOUNT, bytes(16), sid + struct.pack("<Q", 1) + rr.account(1), rr.SEQUENCED)
        assert (r[0], r[3], r[5]) == (MOVED, bytes(16), go(1)), r
    for epoch, runs, only in ((2, "1*4095,0*1", 4095), (3, "1*6,0*1,1*4089", 6)):
        n.adopt(epoch, runs)
        assert {slot(n.client(s).create(1)) for s in (0, 1) for _ in range(5)} == {only}  # one shard has none
        empty = 1 - only % 2
        here, there = n.client(empty).create(1), next(i for i in iter(lambda: os.urandom(16), 0) if slot(i) % 2 == empty)
        if epoch == 3:  # the shard that made it has no slot any more
            again = n.client(1).ask(rr.CREATE, rr.ACCOUNT, bytes(16), first + rr.account(1), rr.SEQUENCED)
            assert (again[0], again[3]) == (0, made[3]), (made, again)
        for sid in ([old] if epoch == 3 else []) + [opened(n, empty)]:
            for k, kind, what, target, body, want in (
                    (2, rr.CREATE, rr.ACCOUNT, bytes(16), rr.account(1), (NOT_OWNER, bytes(16), b"")),
                    (3, rr.EXEC, rr.DEPOSIT, here, rr.amount(1), (NOT_OWNER, here, b"")),
                    (4, rr.EXEC, rr.DEPOSIT, there, rr.amount(1), (MOVED, there, go(epoch)))):
                r = n.client(empty).ask(kind, what, target, sid + struct.pack("<Q", k) + body, rr.SEQUENCED)
                assert (r[0], r[3], r[5]) == want, (epoch, k, r)
        if epoch == 2:
            old = opened(n, 1)
            first = old + struct.pack("<Q", 1)
            made = n.client(1).ask(rr.CREATE, rr.ACCOUNT, bytes(16), first + rr.account(1), rr.SEQUENCED)
            assert made[0] == 0 and slot(made[3]) == only, made
        r = n.client(1 - empty).ask(rr.CREATE, rr.ACCOUNT, bytes(16), opened(n, 1 - empty) + struct.pack("<Q", 1) + rr.account(1),
                                    rr.SEQUENCED)
        assert r[0] == 0 and slot(r[3]) == only, r
    # Its only slot came back and waits for its data: not another group's, and no shard of this one has any other.
    for epoch, back in ((4, 6), (6, 4095)):
        n.adopt(epoch, "1*4096")
        r = n.client().ask(rr.CREATE, rr.ACCOUNT, bytes(16), rr.account(1))
        assert (r[0], r[5]) == (MOVED, go(epoch)), r
        n.adopt(epoch + 1, without(set(range(4096)) - {back}), arrived=f"{back}:77:3")
        for when in ("adopted", "restarted"):
            for s in (0, 1):
                sid = opened(n, s)
                for k, body, flags in ((0, b"", 0), (1, sid + struct.pack("<Q", 1), rr.SEQUENCED)):
                    r = n.client(s).ask(rr.CREATE, rr.ACCOUNT, bytes(16), body + rr.account(1), flags)
                    assert (r[0], r[3], r[5]) == (MIGRATING, bytes(16), go(epoch + 1, 0)), (when, s, k, r)
            if when == "adopted":
                n.stop(signal.SIGKILL)
                n.start()
    n.stop()


def opened(n, shard):
    r = n.client(shard).ask(rr.OPEN)
    assert r[0] == 0 and slot(r[3]) % 2 == shard, r
    return r[3]


def as_witness(server):
    getattr(sys.modules.get("sitecustomize"), "witness", lambda port: None)(server.getsockname()[1])
    return server


def mute(witness):
    """A control member in front of that one, which says nothing about the map until it is told to."""
    control, mapless = as_witness(socket.create_server(("127.0.0.1", 0))), threading.Event()
    mapless.set()

    def serve():
        while True:
            try:
                s, _ = control.accept()
            except OSError:
                return
            with s, contextlib.suppress(OSError):
                line = s.makefile().readline().strip()
                if not (mapless.is_set() and line.startswith("PLACEMENT")):
                    s.sendall(((fc.ask(witness, line, 5) or "") + "\n").encode())

    threading.Thread(target=serve, daemon=True).start()
    return control, mapless


def unkept(work, n):
    n.map(1, "0*4096")
    n.start()
    x = n.client().create(1000)
    os.mkdir(f"{n.dir}/placement.tmp")  # where the next map is written first
    n.map(2, without({slot(x)}))
    said = f"control: cannot write {n.dir}/placement: placement epoch 2 is not adopted\n"
    fc.wait(lambda: said in open(n.log).read(), "the refusal")
    time.sleep(2.2)
    assert open(n.log).read().count(said) == 1
    for when in ("running", "started without the control plane"):
        assert " epoch=1 " in fc.ask(n.admin, "HEALTH") and n.client().balance(x) == 1000, when
        assert " epoch=1 " in open(f"{n.dir}/placement").read()
        if when == "running":
            n.stop(signal.SIGKILL)
            control, mapless = mute(n.w)
            n.control = control.getsockname()[1]
            assert "provisional" in n.start()
    os.rmdir(f"{n.dir}/placement.tmp")
    n.stop()
    control.close()
    # It is in place, but a power cut could take it back.
    armed, n.control = f"{work}/armed", n.w
    n.map(3, "0*4096")
    with fc.unsynced(n.dir, armed):
        n.start()
    n.at(3)
    open(armed, "w").close()
    n.map(4, without({slot(x)}))
    said = said.replace("epoch 2", "epoch 4")
    fc.wait(lambda: said in open(n.log).read(), "the refusal")
    time.sleep(2.2)
    assert open(n.log).read().count(said) == 1 and open(n.log).read().count("failed sync /n1\n") == 1
    assert " epoch=3 " in fc.ask(n.admin, "HEALTH") and n.client().balance(x) == 1000
    os.unlink(armed)
    n.at(4)
    assert " epoch=4 " in open(f"{n.dir}/placement").read() and n.client().ask(rr.EXEC, rr.BALANCE, x)[0] == MOVED
    n.stop()


def rival(work, n):
    """Other starts on the same directory, and files that cannot be read."""
    n.map(1, "0*4096")
    n.start()
    args = ["--node-id", "1", "--data-dir", n.dir, *n.authority]
    with as_witness(socket.create_server(("127.0.0.1", 0))) as control:  # answers with what was right when it was asked
        text, asked, go_on = open(f"{n.dir}/placement").read().strip(), threading.Event(), threading.Event()

        def serve():
            while True:
                try:
                    s, _ = control.accept()
                except OSError:
                    return
                with s, contextlib.suppress(OSError):  # one who asked is killed
                    s.makefile().readline()
                    asked.set()
                    go_on.wait(20)
                    s.sendall(f"MAP {text}\n".encode())

        threading.Thread(target=serve, daemon=True).start()
        late = ["--control", f"127.0.0.1:{control.getsockname()[1]}", *args]
        in_use = f"control: data directory {n.dir} is in use by another engine (its lock is held)"
        assert fails(late) == (1, in_use) and not asked.is_set()
        # It had the directory first, and its answer is late: no other starts meanwhile.
        n.stop()
        p = subprocess.Popen([f"{BUILD}/snc_server", *late], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        assert asked.wait(20)
        assert fails(["--control", f"127.0.0.1:{n.w}", *args]) == (1, in_use)
        p.kill()
        p.wait()
        go_on.set()
        n.start()
        n.adopt(2, "0*4096")
        assert fails(late) == (1, in_use) and " epoch=2 " in open(f"{n.dir}/placement").read()
        n.stop()
        assert fails(late) == (1, "control: the stored map is newer than the control plane's")
    args = ["--control", f"127.0.0.1:{n.w}", *args]
    for name, empty in (("node", "this data directory belongs to node "),
                        ("placement", f"the stored placement map is malformed: {n.dir}/placement")):
        at = f"{n.dir}/{name}"
        had = open(at).read()
        open(at, "w").close()
        assert fails(args) == (1, f"control: {empty}"), name
        os.unlink(at)
        os.mkdir(at)
        assert fails(args) == (1, f"control: cannot read {at}: Is a directory"), name
        os.rmdir(at)
        with open(at, "w") as f:
            f.write(had[:-9])
        assert fails(args)[0] == 1 or name == "node"
        with open(at, "w") as f:
            f.write(had)
    n.start()
    n.stop()


def before(work, n):
    n.map(1, "0*4096")
    os.environ["SNC_EXCHANGE_BUDGET"] = "9999"  # so that what waits for a shard is what refuses
    n.start("--debug-admin")
    del os.environ["SNC_EXCHANGE_BUDGET"]
    c = n.client()
    some = [c.create(1000) for _ in range(120)]
    far = next(i for i in some if slot(i) % 2 == 0)
    beside = next(i for i in (n.client(1).create(1) for _ in range(99)) if slot(i) % 2)
    some = [i for i in some if slot(i) % 2 == 0 and slot(i) != slot(far)][:36]
    n.adopt(2, without({slot(far)}))
    near = (rr.CREATE, rr.ACCOUNT, far, rr.account(1))
    asks = [(rr.EXEC, rr.BALANCE, far), (rr.EXEC, rr.DEPOSIT, far, rr.amount(1)), (rr.DELETE, 0, far), near]
    assert [n.client().ask(*a)[0] for a in asks] == [MOVED] * 4
    for to, of in ((far, some[:18]), (beside, some[18:])):
        if to == beside:
            assert fc.ask(n.admin, "DEBUG STALL 1 4000") == "OK"  # so what goes there stays here
        for i in of:
            # What no disk has yet counts too. The last of each batch to the other group waits for it.
            for k in range(64):
                c.send(rr.EXEC, rr.TRANSFER, i, to + rr.amount(1), 0 if k == 63 and to == far else rr.APPLIED)
            said = {c.recv()[0] for _ in range(64)}
            assert said == {0} or to == beside and said <= {0, OVERLOADED}, (to, said)
    got = [n.client().ask(*a) for a in asks]
    assert [(r[0], r[3]) for r in got] == [(MOVED, far)] * 2 + [(OVERLOADED, far), (OVERLOADED, bytes(16))], got
    n.stop(signal.SIGKILL)
    other, = free_ports(1, span=2)
    for reads, want in (([], [STANDBY] * 4), (["--standby-reads", "1000"], [MOVED, MOVED, STANDBY, STANDBY])):
        shutil.rmtree(n.dir)
        n.start("--standby", str(other), *reads)
        got = [n.client(p).ask(*a)[0] for p in (0, 1) for a in asks]
        assert got == want * 2, (reads, got)
        n.stop(signal.SIGKILL)


def fails(args, **more):
    r = subprocess.run([f"{BUILD}/snc_server", *args], capture_output=True, text=True, timeout=40, **more)
    return r.returncode, (r.stderr.splitlines() or [""])[-1]


def generation(work, n):
    n.map(1, "0*4096")
    shared, own = f"{work}/shared", f"{n.dir}/links_generation"
    n.start()
    fresh = open(own, "rb").read()
    n.stop()
    args = ["--control", f"127.0.0.1:{n.w}", "--node-id", "1", "--data-dir", n.dir, *n.authority]
    os.unlink(own)
    missing = (f"snc_server: not started: links generation: {own} is missing in a data directory that already holds state; "
               "refusing to guess a lower links incarnation (peers would refuse it). Restart with "
               "--links-generation-min G, G above the highest incarnation the peers report for this member (GAUGES "
               "xnode_highest_incarnation, or their refusal log)")
    assert fails(args) == (1, missing)
    assert not os.path.exists(own)
    said = n.start("--links-generation-min", "9")
    assert f"snc: links generation: raising {own} from 0 to the operator floor 9 (--links-generation-min)\n" in said
    n.stop()
    with open(own, "rb") as f:
        raised = f.read()
    assert struct.unpack_from("<Q", raised, 8)[0] >= 9 and len(raised) == 24
    damaged = (f"snc_server: not started: links generation: {own} is truncated or corrupt; refusing to start (never reused "
               "or reset: restart with --links-generation-min G after establishing a safe floor)")
    for bad in (raised[:23], raised[:8] + b"\x77" + raised[9:], b"X" + raised[1:], raised[:20] + b"\1" + raised[21:], b""):
        with open(own, "wb") as f:
            f.write(bad)
        assert fails(args) == (1, damaged), bad
    with open(own, "wb") as f:
        f.write(fresh)
    # A file of the operator's that is not there yet, for a space that is not new.
    assert fails([*args, "--links-generation-file", shared]) == (1, missing.replace(own, shared))
    n.start("--links-generation-file", shared, "--links-generation-min", "5")
    got = fails(["--cluster", f"127.0.0.1:{n.link}:2", "--shards", "2", "--data-dir", f"{work}/two", "--leases",
                 f"127.0.0.1:{n.w}", *n.authority, "--links-generation-file", shared])
    assert got == (1, f"snc_server: not started: links generation: {shared} is in use by another engine ({shared}.lock is "
                   "locked: Resource temporarily unavailable); two allocators on one file could hand out the same "
                   "incarnation, refusing to start"), got
    n.stop()


def refused(work, n):
    member = ["--cluster", f"127.0.0.1:{n.link}:2", "--data-dir", f"{work}/d", "--leases", f"127.0.0.1:{n.w}"]
    auth = ["--lease-authority", witness_state.authority_id(BUILD, n.w)]
    assert fails(["--control", f"127.0.0.1:{n.w}", "--node-id", "1", "--data-dir", f"{work}/early", *auth]) == (
        1, "control: the cluster has no placement yet (snc_ctl init)")
    got = fails(["--cluster", ",".join(["a:1:1"] * 256), *member[2:], *auth])
    assert got == (2, "snc_server: refused: cluster: 1 to 255 groups"), got
    for spec, why in (("a:1", "expected host:link_port:shards[:client_port], got 'a:1'"),
                      ("a:x:1", "bad number in 'a:x:1'"), ("a:0:1", "bad entry 'a:0:1'"), ("a:1:0", "bad entry 'a:1:0'"),
                      ("a:1:70000", "bad entry 'a:1:70000'"),
                      ("a:1:1|b:1:2", "members of one group with different shard counts in 'a:1:1|b:1:2'")):
        got = fails(["--cluster", spec, *member[2:], *auth])
        assert got == (2, f"snc_server: --cluster refused: cluster: {why}"), got
    got = fails([*member, "--group", "3", *auth])
    assert got == (2, "snc_server: --group 3, but the --cluster list has 1 groups"), got
    n.map(1, "0*4096")
    d, auth = f"{work}/d", ["--lease-authority", witness_state.authority_id(BUILD, n.w)]
    control, lease = ["--control", f"127.0.0.1:{n.w}"], ["--leases", f"127.0.0.1:{n.w}"]
    member = ["--cluster", f"127.0.0.1:{n.link}:2", "--data-dir", d, *lease]
    needs = "--control needs --node-id and --data-dir, and replaces --cluster"
    for args, rc, why in [
            ([*control, "--data-dir", d], 2, needs), ([*control, "--node-id", "1"], 2, needs),
            ([*control, "--node-id", "4294967296", "--data-dir", d], 2, needs), (["--node-id", "1", *member], 2, needs),
            ([*control, "--node-id", "1", *member], 2, needs),
            ([*control, "--node-id", "1", "--data-dir", d, "--space-uuid", SPACE], 2,
             "--control takes the group's space from the placement map, never --space-uuid (N1)"),
            ([*control, "--node-id", "9", "--data-dir", d], 1, "control: node 9 is in no group of the placement map"),
            (["--links-generation-min", "0"], 2, "--links-generation-min takes a number above 0"),
            (["--links-generation-min", "7x"], 2, "--links-generation-min takes a number above 0"),
            (["--control", "h:0"], 2, "--control takes [NAME@]HOST:PORT[,...]"),
            ([*member, "--xnode-hb-ms", "400"], 2, "snc_server: refused: node-link timers: need 0 < T_hb < T_dead < T_release, "
             "T_dead >= 3 T_hb and T_block >= T_dead (xnode_hb_ms 400, xnode_dead_ms 1000, xnode_release_ms 3000, "
             "xnode_block_ms 2000)"),
            ([*member, "--xnode-dead-ms", "3000"], 2, "snc_server: refused: node-link timers: "),
            ([*member, "--xnode-block-ms", "999"], 2, "snc_server: refused: node-link timers: "),
            ([*member, "--audit-dir", work, "--links-generation-file", f"{work}/gen"], 2,
             f"snc_server: --audit-dir {work} holds --links-generation-file {work}/gen: AUDIT NAME could replace it"),
            ([*member, "--links-generation-file", f"{work}/none/gen"], 1,
             f"snc_server: not started: links generation: cannot open {work}/none/gen.lock: No such file or directory")]:
        r = subprocess.run([f"{BUILD}/snc_server", "--port", str(n.base), *args, *auth], capture_output=True, text=True,
                           timeout=30)
        last = (r.stderr.splitlines() or [""])[-1]
        assert r.returncode == rc and last.startswith(why) and (why.endswith(": ") or last == why), (args, r)
        assert rc == 1 or not os.path.exists(d), args
        shutil.rmtree(d, ignore_errors=True)
    r = subprocess.run([f"{BUILD}/snc_server", *control, *lease, "--node-id", "1", "--data-dir", d, *auth],
                       capture_output=True, text=True, timeout=30)
    assert (r.returncode, r.stderr) == (2, "--leases: with --control, mint leases come from the control members\n"), r


def says(witness, answers):
    """The port of a control member that gives these answers, and else that one's."""
    control = as_witness(socket.create_server(("127.0.0.1", 0)))

    def serve():
        while True:
            s, _ = control.accept()
            with s, contextlib.suppress(OSError):
                line = s.makefile().readline().strip()
                s.sendall(((answers.get(line) or fc.ask(witness, line, 5) or "") + "\n").encode())

    threading.Thread(target=serve, daemon=True).start()
    return control.getsockname()[1]


def words(work, n):
    auth, gen = ["--lease-authority", witness_state.authority_id(BUILD, n.w)], f"{work}/gen"
    lease = ["--leases", f"127.0.0.1:{n.w}", *auth]
    two, d = ["--cluster", f"127.0.0.1:{n.link}:2"], ["--data-dir", f"{work}/d"]
    for more, why in (
            (["--cpus", str(min(os.sched_getaffinity(0)))],
             "snc_server: group 0 has 2 shards in --cluster, but --cpus gives 1; list 2 CPUs or add --shards 2"),
            (["--shards", "3"],
             "snc_server: group 0 has 2 shards in --cluster, but --shards gives 3; pass --shards 2 or leave it out"),
            (["--member", "5"], "snc_server: --member 5, but group 0 has 1 members"),
            (["--move-units", "yes"], "--move-units takes on or off"),
            (["--move-unit-us", "10000001"], "--move-unit-us takes a positive number"),
            *(([flag, v], f"{flag} takes a positive number") for v in ("0", "7x")
              for flag in ("--move-unit-us", "--move-unit-bytes", "--move-window-bytes"))):
        assert fails([*two, *d, *lease, *more]) == (2, why), more
    assert fails(["--cluster", f"10.1.2.3:{n.link}:2", *d, *lease]) == (
        2, "snc_server: --cluster names this node (group 0 member 0) at 10.1.2.3, but its listeners bind 127.0.0.1: nothing "
           "would answer there. Pass --host 10.1.2.3 (or --host 0.0.0.0 for every interface), with --tls-dir off loopback "
           "(docs/LISTENER_EXPOSURE.md)")
    assert fails([*two, *d, *lease, "--space-uuid", SPACE]) == (
        1, "snc_server: not started: a new primary's space UUID is generated, or comes from the --control placement map, "
           "never supplied (N1): start it without one, then start its standby with the UUID it reports")
    os.mkdir(gen + ".tmp")  # where it is written first
    for more, why in ([], "cannot create"), (["--links-generation-min", "4"], "cannot store the floor in"):
        got = fails([*two, *d, *lease, "--links-generation-file", gen, *more])
        assert got == (1, f"snc_server: not started: links generation: {why} {gen}"), got
        shutil.rmtree(f"{work}/d", ignore_errors=True)

    garbled, odd, none_ = (says(n.w, {"PLACEMENT GET": a}) for a in ("MAP v1 x", "WHAT", "NONE"))
    me = ["--node-id", "1", *auth, "--data-dir"]
    for port, why in ((garbled, f"a malformed map from 127.0.0.1:{garbled}"), (odd, f"127.0.0.1:{odd}: WHAT"),
                      (1, "no control member answered")):
        assert fails(["--control", f"127.0.0.1:{port}", *me, d[1]]) == (1, f"control: {why}, and no map is stored"), why
    n.map(1, "0*4096")
    n.control = f"{garbled},127.0.0.1:{odd},127.0.0.1:{n.w}"
    here = "control: node 1, group 0 member 0, placement epoch 1"
    said = n.start()
    assert here + "\n" in said and re.search(
        rf"^cluster: group 0 of 2 \(member 0\), slots 0-4095, node links on ports {n.link}-{n.link + 1} while primary "
        r"\(map crc [0-9a-f]{8}, placement epoch 1\)$", said, re.M), said
    n.stop()
    assert fails(["--control", f"127.0.0.1:{none_}", *me, n.dir]) == (
        1, "control: the cluster has no placement yet (snc_ctl init)")
    n.control = garbled
    assert here + " (stored map: the control plane did not answer; provisional)\n" in n.start()
    n.stop()
    n.control, own = n.w, f"{n.dir}/links_generation"
    os.mkdir(own + ".tmp")
    said = n.start()
    assert re.search(rf"^snc: links generation: cannot store \d+ in {own} \(Is a directory\): no links instance$", said, re.M), said
    n.stop()
    assert fails(["--cluster", f"127.0.0.1:{n.link}:1", "--data-dir", n.dir, *lease]) == (
        1, f"snc_server: not started: cluster: data directory {n.dir} holds 2 shards, but its group has 1; refusing to remap "
           "a cluster member's state (docs/SHARD_COUNT_D3.md)")
    n.p = subprocess.Popen([f"{BUILD}/snc_server", *two, "--port", str(n.base), "--admin-port", str(n.admin), *lease],
                           stdout=open(n.log, "w"), stderr=subprocess.STDOUT)
    fc.wait(lambda: fc.ask(n.admin, "HEALTH"), "the node in memory")
    assert ("snc: no links generation (no data directory, no --links-generation-file): node links stay closed\n"
            in open(n.log).read())
    n.stop()


def adopt(work, n):
    """A directory from before role files, and the group's other member as a listener that answers what it is told."""
    with socket.create_server(("127.0.0.1", 0)) as peer:
        says = {}

        def serve():
            while True:
                try:
                    s, _ = peer.accept()
                except OSError:
                    return
                with s:
                    line = s.makefile().readline().strip()
                    if says.get(line):
                        s.sendall((says[line] + "\n").encode())

        threading.Thread(target=serve, daemon=True).start()
        port = peer.getsockname()[1]
        n.map(1, "0*4096", peer=port)
        n.start()
        n.stop()
        dirs = types.SimpleNamespace(work=work)
        fc.make_legacy(dirs, 1)

        def start(*more):
            r = subprocess.run([f"{BUILD}/snc_server", "--control", f"127.0.0.1:{n.w}", "--node-id", "1", "--data-dir", n.dir,
                                *n.authority, "--adopt-role", "primary", *more], capture_output=True, text=True, timeout=40)
            assert r.returncode == 1 and fc.read_role(dirs, 1) is None, r
            return r.stderr.splitlines()[-1]

        def health(role, term=0, space=SPACE, move="NO unknown request"):
            says.update({"HEALTH": f"role={role} term={term} uuid={space} epoch=1", "MOVE ROLE": move})

        who = f"group member 127.0.0.1:{port}"
        serving = who + " is serving as primary or promoting (role {}) of this space"
        for answer, why in [
                (("p",), serving.format("p")), (("n",), serving.format("n")),
                (("s", 0, SPACE, "ROLE m 1 0"), serving.format("m")), (("s", 0, SPACE, "ROLE p 1 0"), serving.format("p")),
                (("f", 0), f"{who} was this space's primary at term 0 (fenced), not older than this directory's 0"),
                (("s", 1), f"{who} is at term 1, newer than this directory's 0 (this directory is stale)"),
                (("s", 0, "22"), f"{who} gave an unreadable answer: role=s term=0 uuid=22 epoch=1")]:
            health(*answer)
            assert start() == f"snc_server: not started: --adopt-role primary: {why}", (answer, why)
        says.clear()
        silent = f"snc_server: not started: --adopt-role primary: {who} did not answer; it may be the primary (refused until it answers)"
        assert start() == silent
        n.map(2, "0*4096", peer=0)
        assert start() == ("snc_server: not started: --adopt-role primary: a member of this group has no admin port in the "
                           "map, so its role cannot be asked")
        n.witness.kill()
        n.witness.wait()
        assert start() == "snc_server: not started: --adopt-role primary: the control plane did not answer (stored map only)"
        n.up_witness()
        n.map(3, "0*4096", peer=port)
        health("s")
        n.p = subprocess.Popen([f"{BUILD}/snc_server", "--control", f"127.0.0.1:{n.w}", "--node-id", "1", "--data-dir", n.dir,
                                *n.authority, "--adopt-role", "primary", "--admin-port", str(n.admin)],
                               stdout=open(n.log, "a"), stderr=subprocess.STDOUT)
        fc.wait(lambda: fc.ask(n.admin, "HEALTH"), "adopted")
        assert fc.read_role(dirs, 1) == "primary\n"
        assert f"adopt: {who} is role s at term 0 (not newer)" in open(n.log).read()
        n.stop()


def main():
    cases = {"orders": orders, "arrived": arrived, "kept": kept, "none": none, "unkept": unkept, "rival": rival, "before": before, "generation": generation,
             "refused": refused, "words": words, "adopt": adopt}
    for name in ONLY or ["listed", *cases]:
        work = tempfile.mkdtemp(prefix="snc-cmap-")
        n = None
        try:
            if name == "listed":
                listed(work)
            else:
                n = Node(work, "n1")
                cases[name](work, n)
            print(f"{name}: ok", flush=True)
        except BaseException:
            if n and os.path.exists(n.log):
                print(open(n.log).read()[-3000:])
            raise
        finally:
            if n:
                n.end()
            shutil.rmtree(work, ignore_errors=True)
    print("test_cluster_map: ok")


if __name__ == "__main__":
    main()
