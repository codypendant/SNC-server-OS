#!/usr/bin/env python3
"""AFR-R-34 / AFR-R-19 open case: the lease authority's witness state restored
from an older copy (same authority ID). Real snc_witness and snc_server
processes; every case starts from fresh witnesses and directories.

Prints one line per case: what the authority or the node did, and how many
acknowledged ObjectIDs (or issued blocks) were handed out again.
Exits 1 if an outcome differs from the one recorded in README.md.

Usage: restore_reissue.py BUILD_DIR [RUNS]
"""
import os
import shutil
import struct
import sys
import tempfile
import time

TESTS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "tests")
sys.path.insert(0, TESTS)
import test_async_failover as af  # noqa: E402
import test_fail_closed as fc  # noqa: E402
from witness_state import authority_id, first_start  # noqa: E402

BUILD = sys.argv[1] if len(sys.argv) > 1 else "build"
RUNS = int(sys.argv[2]) if len(sys.argv) > 2 else 1
BLOCK = 1 << 16
ACKED = 8


class Witnesses:
    def __init__(self, work):
        self.work = work
        self.ports = af.free_ports(3)
        self.peers = ",".join(f"127.0.0.1:{p}" for p in self.ports)
        self.procs = [None] * 3
        self.all = []

    def state(self, i):
        return f"{self.work}/w{i}"

    def start(self, i, new=False):
        args = [f"{BUILD}/snc_witness", "--port", self.ports[i], "--state", self.state(i), "--id", i,
                "--peers", self.peers]
        if new:
            args += ["--new-state", "1"]
        else:
            args = first_start(args)
        self.procs[i] = af.Proc([str(a) for a in args])
        self.all.append(self.procs[i])
        assert af.wait_port(self.ports[i]), self.procs[i].text()

    def stop(self, i):
        if self.procs[i]:
            self.procs[i].stop()
            self.procs[i] = None

    def snapshot(self, tag):
        for i in range(3):
            shutil.copy(self.state(i), f"{self.state(i)}.{tag}")

    def restore(self, tag, which):
        for i in which:
            shutil.copy(f"{self.state(i)}.{tag}", self.state(i))

    def take(self):
        """LEASES TAKE from any witness that answers: (lo, hi, id) or None."""
        for p in self.ports:
            r = af.ask(p, f"LEASES TAKE {BLOCK}", timeout=5)
            if r and r.startswith("BLOCK "):
                _, lo, hi, ident = r.split()
                return int(lo), int(hi), ident
        return None

    def ident(self):
        return authority_id(BUILD, self.peers)

    def close(self):
        for p in self.all:
            p.stop()


def overlap(blocks, more):
    return sum(1 for lo, hi, _ in more for a, b, _ in blocks if lo < b and a < hi)


def authority_case(name, prepare):
    """Blocks issued, then the witnesses' state handled by `prepare`, then
    blocks taken again: how many of the new ones overlap issued ones."""
    work = tempfile.mkdtemp(prefix="snc-wrestore-")
    w = Witnesses(work)
    try:
        for i in range(3):
            w.start(i)
        ident = w.ident()
        w.snapshot("old")
        issued = [w.take() for _ in range(4)]
        assert all(issued), issued
        again = prepare(w)
        again = [b for b in again if b]
        same_id = all(b[2] == ident for b in again)
        n = overlap(issued, again)
        return f"{name}: {len(again)} blocks taken after, {n} reissue an issued block, identity " \
               f"{'unchanged' if same_id else 'changed'}", n, (len(again), same_id)
    finally:
        w.close()
        shutil.rmtree(work, ignore_errors=True)


def a1_all_restored(w):
    for i in range(3):
        w.stop(i)
    w.restore("old", range(3))
    for i in range(3):
        w.start(i)
    return [w.take() for _ in range(4)]


def a2_one_restored(w):
    w.stop(1)
    w.restore("old", [1])
    w.start(1)
    return [w.take() for _ in range(4)]


def a4_two_restored_all_up(w):
    for i in (1, 2):
        w.stop(i)
    w.restore("old", [1, 2])
    for i in (1, 2):
        w.start(i)
    return [w.take() for _ in range(4)]


def a5_two_restored_newest_down(w):
    for i in range(3):
        w.stop(i)
    w.restore("old", [1, 2])
    w.start(1)
    w.start(2)
    return [w.take() for _ in range(4)]


def a6_wiped(w):
    for i in range(3):
        w.stop(i)
        os.unlink(w.state(i))
        w.start(i, new=True)
    return [w.take() for _ in range(4)]


def a3_f9_window():
    """F9's window: one witness misses the takes (down), the one that saw them
    is restored, the third (newest) is down when the stale one comes back."""
    work = tempfile.mkdtemp(prefix="snc-wrestore-")
    w = Witnesses(work)
    try:
        for i in range(3):
            w.start(i)
        ident = w.ident()
        w.snapshot("old")
        w.stop(2)
        issued = [w.take() for _ in range(4)]
        assert all(issued), issued
        w.stop(1)
        w.restore("old", [1])
        w.start(1)
        w.stop(0)
        w.start(2)
        again = [b for b in (w.take() for _ in range(4)) if b]
        n = overlap(issued, again)
        same_id = all(b[2] == ident for b in again)
        return f"A3 one witness restored, one stale, the newest down (F9 window): {len(again)} blocks taken after, " \
               f"{n} reissue an issued block, identity {'unchanged' if same_id else 'changed'}", n, (len(again), same_id)
    finally:
        w.close()
        shutil.rmtree(work, ignore_errors=True)


def create(cli):
    args = struct.pack("<qQBB6s64s96s", 1000, 1, 1, 1, b"", b"e", b"n")
    st, _, oid, _ = fc.request(cli, 2, fc.ACCOUNT, b"\0" * 16, args)
    return st, bytes(oid)


def acked(cli, n=ACKED):
    out = []
    for _ in range(n):
        st, oid = create(cli)
        assert st == fc.OK, st
        out.append(oid)
    return out


def lease_of(oid):
    hi, = struct.unpack_from("<Q", oid, 0)
    return hi & ((1 << 56) - 1)


class Node:
    def __init__(self, work, w, ident, name, uuid, args):
        self.cli, self.adm = af.free_ports(2)
        self.proc = af.Proc([str(a) for a in [f"{BUILD}/snc_server", "--data-dir", f"{work}/{name}", "--port",
                                              self.cli, "--admin-port", self.adm, "--space-uuid", uuid, "--objects",
                                              "10000", "--shards", "2", "--leases", w.peers, "--lease-authority",
                                              ident] + args])
        w.all.append(self.proc)

    def up(self):
        return af.wait_port(self.adm, 30) and af.wait_port(self.cli, 30)

    def refused(self, timeout=30):
        t_end = time.time() + timeout
        while self.proc.p.poll() is None and time.time() < t_end:
            time.sleep(0.05)
        return self.proc.p.poll() not in (None, 0)

    def leases(self):
        r = af.ask(self.adm, "STATUS") or ""
        m = [f for f in r.split() if f.startswith("leases=")]
        return m[0][7:] if m else None


def restore_all(w):
    for i in range(3):
        w.stop(i)
    w.restore("old", range(3))
    for i in range(3):
        w.start(i)


def node_case(name, body):
    work = tempfile.mkdtemp(prefix="snc-wrestore-")
    w = Witnesses(work)
    try:
        for i in range(3):
            w.start(i)
        ident = w.ident()
        return body(work, w, ident)
    finally:
        w.close()
        shutil.rmtree(work, ignore_errors=True)


def n1_same_dir_restart(work, w, ident):
    """The directory that used the block restarts after the restore."""
    w.snapshot("old")
    repl = af.free_ports(1)[0]
    p = Node(work, w, ident, "p", "b7" * 16, ["--replica-of", f"127.0.0.1:{repl}", "--async-replica"])
    assert p.up(), p.proc.text()
    ids = acked(p.cli)
    p.proc.stop()
    restore_all(w)
    p2 = Node(work, w, ident, "p", "b7" * 16, ["--replica-of", f"127.0.0.1:{repl}", "--async-replica"])
    ok = p2.refused() and "below one this directory used" in p2.proc.text()
    n = 0 if ok else len(set(ids) & set(acked(p2.cli))) if p2.up() else None
    return f"N1 same directory restarted after the restore: {'refused (below-used check)' if ok else 'STARTED'}, " \
           f"{n} of {len(ids)} acked IDs reissued", n, ok


def pair(work, w, ident, uuid, sync=False):
    repl = af.free_ports(1)[0]
    s = Node(work, w, ident, "s", uuid, ["--standby", repl])
    assert s.up(), s.proc.text()
    mode = ["--replica-timeout-ms", "0"] if sync else ["--async-replica"]
    p = Node(work, w, ident, "p", uuid, ["--replica-of", f"127.0.0.1:{repl}"] + mode)
    assert p.up(), p.proc.text()
    t_end = time.time() + 30
    while not os.path.exists(f"{work}/s/lease_authority") and time.time() < t_end:
        time.sleep(0.05)
    assert os.path.exists(f"{work}/s/lease_authority"), s.proc.text() + "\n---\n" + p.proc.text()
    return s, p, repl


def promote(work, w, ident, uuid, repl):
    s = Node(work, w, ident, "s", uuid, ["--standby", repl])
    assert s.up(), s.proc.text()
    assert af.ask(s.adm, "PROMOTE") == "OK"
    t_end = time.time() + 30
    while time.time() < t_end:
        if "promoted to primary" in s.proc.text():
            return s, True
        if "promote refused" in s.proc.text():
            return s, False
        time.sleep(0.05)
    return s, False


def n2_async_failover_standby_missed(work, w, ident):
    """Async pair: the standby verified the authority, then missed every
    create of the primary's block; restore, then failover."""
    uuid = "c4" * 16
    w.snapshot("old")
    s, p, repl = pair(work, w, ident, uuid)
    s.proc.stop()
    ids = acked(p.cli)
    p.proc.stop()
    restore_all(w)
    s2, promoted = promote(work, w, ident, uuid, repl)
    if not promoted:
        return f"N2 async failover, standby missed the block's creates: promotion refused: " \
               f"{s2.proc.wait_for('promote refused.*', 1)}", None, False
    new = acked(s2.cli)
    n = len(set(ids) & set(new))
    return f"N2 async failover, standby missed the block's creates: promoted, block {s2.leases()}, " \
           f"{n} of {len(new)} new IDs are IDs the old primary acknowledged", n, True


def n3_standby_received(work, w, ident):
    """Sync pair (no degrade): every acked create reached the standby."""
    uuid = "d5" * 16
    w.snapshot("old")
    s, p, repl = pair(work, w, ident, uuid, sync=True)
    ids = acked(p.cli)
    s.proc.stop()
    p.proc.stop()
    restore_all(w)
    s2, promoted = promote(work, w, ident, uuid, repl)
    why = s2.proc.wait_for("promote refused.*", 1) or ""
    if not promoted:
        refused = "a replicated ID is in the fresh lease block" in why
        return f"N3 sync failover, standby holds the creates: promotion refused ({why.strip()}), " \
               f"0 of {len(ids)} reissued", 0, refused
    new = acked(s2.cli)
    n = len(set(ids) & set(new))
    return f"N3 sync failover, standby holds the creates: PROMOTED, {n} of {len(new)} reissued", n, False


def n4_other_space(work, w, ident, first_running):
    """A second space on the same authority takes a block after the restore;
    the first space's primary is still running (not restarted), or stopped."""
    w.snapshot("old")
    r1, r2 = af.free_ports(2)
    a = Node(work, w, ident, "a", "e6" * 16, ["--replica-of", f"127.0.0.1:{r1}", "--async-replica"])
    assert a.up(), a.proc.text()
    ids = acked(a.cli)
    if not first_running:
        a.proc.stop()
    restore_all(w)
    b = Node(work, w, ident, "b", "f7" * 16, ["--replica-of", f"127.0.0.1:{r2}", "--async-replica"])
    if not b.up():
        return f"N4 second space: start refused: {b.proc.text()[-200:]}", None, False
    new = acked(b.cli)
    n = len(set(ids) & set(new))
    more, later = "", None
    if first_running:
        later_a = acked(a.cli)
        later_b = acked(b.cli)
        later = len(set(later_a) & set(later_b))
        more = f"; both still minting: {later} of {len(later_b)} further IDs identical"
    state = "running, not restarted" if first_running else "stopped"
    return f"N4 second space on the same authority (first primary {state}): started, blocks {a.leases() or '-'} " \
           f"and {b.leases()}, {n} of {len(new)} new IDs are the first space's acked IDs{more}", n, later if first_running else True


def n5_cluster_groups(work, w, ident):
    """Two groups of one static cluster on the authority: group 1 takes its
    block after the restore. Same lease, disjoint slots."""
    w.snapshot("old")
    l0, l1, c0, c1, a0, a1 = af.free_ports(6)
    cluster = f"127.0.0.1:{l0}:1:{c0},127.0.0.1:{l1}:1:{c1}"

    def node(group, port, adm):
        p = af.Proc([str(a) for a in [f"{BUILD}/snc_server", "--shards", 1, "--objects", 1000, "--port", port,
                                      "--admin-port", adm, "--cluster", cluster, "--group", group, "--member", 0,
                                      "--links-generation-file", f"{work}/gen{group}", "--leases", w.peers,
                                      "--lease-authority", ident]])
        w.all.append(p)
        assert af.wait_port(port, 30), p.text()
        return p
    node(0, c0, a0)  # in memory (no --data-dir): no superblock evidence
    ids = acked(c0, 64)
    restore_all(w)
    node(1, c1, a1)
    new = acked(c1, 64)
    l0s, l1s = {lease_of(i) for i in ids}, {lease_of(i) for i in new}
    same = l0s == l1s
    n = len(set(ids) & set(new))
    return f"N5 second group of one static cluster after the restore: minted under {'the same lease as' if same else 'other leases than'} " \
           f"group 0 ({sorted(l1s)}), {n} of {len(new)} new IDs are group 0's acked IDs (slots disjoint)", n, same


def main():
    results = {}
    for run in range(RUNS):
        cases = [
            ("A1", lambda: authority_case("A1 all three witnesses restored", a1_all_restored)),
            ("A2", lambda: authority_case("A2 one witness restored, all up", a2_one_restored)),
            ("A3", a3_f9_window),
            ("A4", lambda: authority_case("A4 two witnesses restored, all up", a4_two_restored_all_up)),
            ("A5", lambda: authority_case("A5 two witnesses restored, the newest down", a5_two_restored_newest_down)),
            ("A6", lambda: authority_case("A6 all three wiped, started with --new-state 1", a6_wiped)),
            ("N1", lambda: node_case("N1", n1_same_dir_restart)),
            ("N2", lambda: node_case("N2", n2_async_failover_standby_missed)),
            ("N3", lambda: node_case("N3", n3_standby_received)),
            ("N4a", lambda: node_case("N4", lambda wk, w, i: n4_other_space(wk, w, i, False))),
            ("N4b", lambda: node_case("N4", lambda wk, w, i: n4_other_space(wk, w, i, True))),
            ("N5", lambda: node_case("N5", n5_cluster_groups)),
        ]
        print(f"run {run + 1}")
        for key, fn in cases:
            line, n, flag = fn()
            print("  " + line, flush=True)
            results.setdefault(key, []).append((n, flag))
    # (count, flag): A* (blocks reissued, (blocks taken, identity unchanged)); N1/N3 flag = refused for the
    # named reason; N2/N4a flag = promoted/started; N4b flag = identical IDs in the second batch; N5 flag = same lease.
    expected = {"A1": (4, (4, True)), "A2": (0, (4, True)), "A3": (4, (4, True)), "A4": (0, (4, True)),
                "A5": (4, (4, True)), "A6": (4, (4, False)), "N1": (0, True), "N2": (ACKED, True), "N3": (0, True),
                "N4a": (ACKED, True), "N4b": (ACKED, ACKED), "N5": (0, True)}
    bad = [k for k, v in results.items() if any(x != expected[k] for x in v)]
    print("as recorded" if not bad else f"DIFFERS from the record: {bad}")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
