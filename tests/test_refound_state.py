#!/usr/bin/env python3
"""Refound of a restored lease authority, witness side (docs/AFR_AUTHORITY_REFOUND.md
4.1, 4.3, 4.4 steps 1-6; tests T1, T2, T6-T10, T15 of section 10). Real
snc_witness processes and snc_ctl witness-state / refound-state on their
stopped state files; no nodes (those are the rebind's tests).

  refuse    the tool refuses every case of 4.1 (T8, T9), damaged leases values
            and versions without room, and writes nothing
  rewrite   the output: leases replaced exactly, other machines copied, a
            legacy file read as ha/0, empty and pre-identity bodies (T9),
            the printed hash is the file's SHA-256
  a1        every copy restored (A1) with a newer copy kept aside: the
            procedure gives F, V; every member answers NEW; every block
            >= F, none overlapping an issued one (T1)
  a5        two restored, the newest down (A5): same (T1)
  nearlimit V just below 2^63: two takes advance without wrapping
  limit     no newer copy survives: the refound reissues what the lost copy
            issued (R1, a stated limit; asserted so a change shows up)
  unreplaced  one member keeps its restored file: it learns NEW; no value
            with the old ID is chosen afterwards (T2)
  accepted  a copy holds an accepted, uncommitted old value with a higher
            next: F and V cover it, the rewrite clears it, the member left
            holding it does not get it adopted (T10, T15)
  lostcommit after the refound, a value chosen without its COMMIT, its
            proposer gone, a majority restarted: the next block follows it,
            never a second value at its version (T6, T7)
  highwater snc_ctl high-water on a stopped durable node: both records and
            the high-water as the superblock has them (the record scan's
            exact value is checked in test_lease_authority n2); a damaged
            lease_authority file or no superblock: exit 1
  procedure the whole refound with a real durable node: every witness
            restored after the node took blocks, steps 1-7; the node refuses
            NEW until it restarts with --rebind-authority, then takes a block
            >= F; an older restore of the node's own directory is not needed
  rebindflag  snc_server refuses a malformed --rebind-authority, one
            without --data-dir, and one whose NEW is not --lease-authority
  inmemory  real in-memory nodes report their granted block in HEALTH and
            STATUS, exactly (T13; step 2 reads them before the stop)
  a3        one copy restored, one stale, the newest down (A3): same as a1 (T1)
  n2 / n2lost  async pair, the standby missed every create, every witness
            restored, the refound, the standby rebound and promoted: with the
            old primary's directory read, none of its acked IDs reissued;
            left out with no newer witness state, all of them are (R1) (T3)
  n4a / n4b  a second space after the restore, the first primary stopped or
            still minting until step 2: the old directory refuses NEW until
            its rebind, then both mint at or above F, no ID twice (T4)
  n5        static cluster: in-memory group 0 counted by its STATUS block,
            durable group 1 refused until its rebind; both mint at or above
            F, no ID twice (T4)
  holder    an in-memory holder that reports no block refuses the refound
            when only stale copies remain; its STATUS block or a covering
            newer copy lets it go on (T13, second half)
  emptybackup  every copy restored from before the first leases round
            (--from 0): the directory recording L rebinds L:NEW and mints at
            or above F; one recording another authority is refused (T14)

Usage: test_refound_state.py BUILD [scenario...]
"""
import hashlib
import os
import re
import shutil
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_async_failover as af  # noqa: E402
import test_fail_closed as fc  # noqa: E402
from witness_state import first_start  # noqa: E402

BUILD = sys.argv[1] if len(sys.argv) > 1 else "build"
ONLY = sys.argv[2:]
BLOCK = 1 << 16
FIRST = 1 << 32
LIMIT = (1 << 56) - 1


def ctl(*args):
    import subprocess
    r = subprocess.run([f"{BUILD}/snc_ctl", *[str(a) for a in args]], capture_output=True, text=True)
    return r.returncode, r.stdout.strip(), r.stderr.strip()


def state_of(path):
    rc, out, err = ctl("witness-state", path)
    assert rc == 0, (path, out, err)
    f = dict(kv.split("=", 1) for kv in out.split()[1:])
    assert f["sha256"] == hashlib.sha256(open(path, "rb").read()).hexdigest(), out
    return f


class Witnesses:
    def __init__(self, work, debug=False):
        self.work = work
        self.ports = af.free_ports(3)
        self.peers = ",".join(f"127.0.0.1:{p}" for p in self.ports)
        self.procs = [None] * 3
        self.all = []
        self.debug = debug

    def state(self, i):
        return f"{self.work}/w{i}"

    def start(self, i):
        args = first_start([f"{BUILD}/snc_witness", "--port", self.ports[i], "--state", self.state(i), "--id", i,
                            "--peers", self.peers] + (["--debug", "1"] if self.debug else []))
        self.procs[i] = af.Proc(args)
        self.all.append(self.procs[i])
        assert af.wait_port(self.ports[i]), self.procs[i].text()

    def stop(self, i):
        if self.procs[i]:
            self.procs[i].stop()
            self.procs[i] = None

    def copy(self, i, tag):
        shutil.copy(self.state(i), f"{self.state(i)}.{tag}")

    def install(self, src, which):
        for i in which:
            shutil.copy(src, self.state(i))

    def take(self, via=None, tries=50):
        for _ in range(tries):
            for i in ([via] if via is not None else range(3)):
                if self.procs[i] is None:
                    continue
                r = af.ask(self.ports[i], f"LEASES TAKE {BLOCK}", timeout=5)
                if r and r.startswith("BLOCK "):
                    _, lo, hi, ident = r.split()
                    return int(lo), int(hi), ident
            time.sleep(0.1)
        raise AssertionError("no block")

    def ident_of(self, i):
        for _ in range(50):
            r = af.ask(self.ports[i], "LEASES ID", timeout=5)
            if r and r.startswith("ID "):
                return r.split()[1]
            time.sleep(0.1)
        raise AssertionError(f"witness {i} gave no ID")

    def close(self):
        for p in self.all:
            p.stop()


def overlap(a, b):
    return sum(1 for lo, hi, _ in b for x, y, _ in a if lo < y and x < hi)


class Refused(Exception):
    pass


def procedure(w, files, lineage, backup_id=None, src=None, out=None, new=None, dirs=(), holders=(), covered=False):
    """Steps 2-5: F and V from every directory, in-memory holder's STATUS block
    and state file read, one rewrite, installed on every witness (hash
    checked). A holder that reported nothing or 0-0 refuses the refound
    unless a surviving witness state is declared to cover it (step 2)."""
    if any(h is None or h[1] == 0 for h in holders) and not covered:
        raise Refused("an expected in-memory holder reported no block and no witness state covers it")
    states = [state_of(f) for f in files]
    floor = max([FIRST] + [high_water(d, lineage) for d in dirs] + [h[1] for h in holders if h] +
                [int(s["next"]) for s in states] +
                [int(s["accepted_next"]) for s in states if s["accepted_next"] != "-"])
    version = 1 + max(max(int(s["chosen_version"]), int(s["open"]),
                          int(s["accepted_version"]) if s["accepted_version"] != "-" else 0) for s in states)
    src = src or files[0]
    out = out or f"{w.work}/refound"
    rc, line, err = ctl("refound-state", src, out, "--from", backup_id or lineage, "--lineage", lineage,
                        "--new", new or "random", "--floor", floor, "--version", version)
    assert rc == 0, (line, err)
    rec = dict(kv.split("=", 1) for kv in line.split()[1:])
    return rec["new"], floor, version, rec["sha256"], out


NOT_DIRS = "not the one this directory took blocks from"


def high_water(d, lineage):
    rc, out, err = ctl("high-water", d)
    f = dict(kv.split("=", 1) for kv in out.split()[1:])
    assert rc == 0 and {f["superblock"], f["file"]} <= {lineage, "0" * 16, "missing"}, (d, out, err)
    return int(f["high_water"])


def status_block(adm):
    m = re.search(r"leases=(\d+)-(\d+)", af.ask(adm, "STATUS") or "")
    return (int(m.group(1)), int(m.group(2))) if m else None


def refound(w, lineage, dirs=(), holders=(), files=None, backup_id=None, covered=False):
    """Steps 3-6 on stopped witnesses: returns (NEW, F) with every member up and answering NEW."""
    new, floor, _, sha, out = procedure(w, files or [w.state(i) for i in range(3)], lineage, backup_id=backup_id,
                                        dirs=dirs, holders=holders, covered=covered)
    w.install(out, range(3))
    for i in range(3):
        st = state_of(w.state(i))
        assert st["sha256"] == sha and int(st["next"]) == floor, (st, floor)
    for i in range(3):
        w.start(i)
    check_members(w, new)
    return new, floor


def check_members(w, new, which=range(3)):
    for i in which:
        got = w.ident_of(i)
        assert got == new, (i, got, new)


# ---------------------------------------------------------------- tool only

def write(path, lines):
    with open(path, "w") as f:
        f.write("".join(l + "\n" for l in lines))


def leases_lines(version, body, open_v=None, promised=0, acc=None):
    return [f"chosen leases {version} {body}", f"open leases {open_v or version + 1}", f"promised leases {promised}",
            f"accepted leases {acc[0]} {acc[1]}" if acc else "accepted leases 0 0 -"]


L = "00000000000000ab"
NEW = "00000000000000cd"


def refuse():
    work = tempfile.mkdtemp(prefix="snc-refound-")
    try:
        good = f"{work}/in"
        write(good, leases_lines(5, f"next {FIRST + 10 * BLOCK} id {L} by 7"))
        base = dict(frm=L, lin=L, new=NEW, floor=FIRST + 10 * BLOCK, version=7)

        def run(src=good, out=None, **kw):
            a = dict(base, **kw)
            out = out or f"{work}/out"
            rc, so, se = ctl("refound-state", src, out, "--from", a["frm"], "--lineage", a["lin"], "--new", a["new"],
                             "--floor", a["floor"], "--version", a["version"])
            return rc, so, se, out

        cases = [
            ("chosen ID is not --from", dict(frm="00000000000000ef", lin="00000000000000ef"), "not --from"),
            ("--from neither --lineage nor 0", dict(lin="00000000000000ef"), "--from must be"),
            ("--lineage 0", dict(frm="0", lin="0"), "--lineage is 0"),
            ("--new equal to --lineage", dict(new=L), "--new must"),
            ("--new 0", dict(new="0"), "--new must"),
            ("--floor below 2^32", dict(floor=FIRST - 1), "below 2^32"),
            ("--version equal to the chosen version", dict(version=5), "--version must be above"),
            ("--version equal to the open instance", dict(version=6), "--version must be above"),
            ("no room for one take", dict(floor=LIMIT - (1 << 32) + 1), "exhausted"),
        ]
        for name, kw, why in cases:
            rc, so, se, out = run(**kw)
            assert rc == 1 and why in se and not os.path.exists(out), (name, rc, so, se)
        rc, so, se, out = run(floor=LIMIT - (1 << 32))
        assert rc == 0, ("room for exactly one take", so, se)
        os.unlink(out)
        # open instance ahead of chosen (unlearned instances): V must pass it
        ahead = f"{work}/ahead"
        write(ahead, leases_lines(5, f"next {FIRST} id {L} by 7", open_v=9))
        rc, so, se, out = run(src=ahead, version=9)
        assert rc == 1 and "above 9" in se and not os.path.exists(out), (so, se)
        # an accepted value: V above its version, F at or above its next
        acc = f"{work}/acc"
        write(acc, leases_lines(5, f"next {FIRST} id {L} by 7", acc=(123, f"6 next {FIRST + 3 * BLOCK} id {L} by 8")))
        rc, so, se, out = run(src=acc, floor=FIRST + 3 * BLOCK - 1)
        assert rc == 1 and "accepted value's next" in se, (so, se)
        rc, so, se, out = run(src=acc, floor=FIRST + 3 * BLOCK)
        assert rc == 0, (so, se)
        os.unlink(out)
        # output exists, input missing, input unreadable, bad arguments
        write(f"{work}/there", ["x"])
        rc, so, se, out = run(out=f"{work}/there")
        assert rc == 1 and "exists" in se and open(f"{work}/there").read() == "x\n", se
        rc, so, se, out = run(src=f"{work}/missing")
        assert rc == 1 and not os.path.exists(out), se
        write(f"{work}/bad", ["chosen leases 5 next 1", "nonsense"])
        rc, so, se, out = run(src=f"{work}/bad")
        assert rc == 2 and not os.path.exists(out), se
        rc, so, se, out = run(new="xyz")
        assert rc == 2 and not os.path.exists(out), se
        rc, so, se, out = run(version="-1")
        assert rc == 2 and not os.path.exists(out), se
        # damaged leases values are refused whole, never read in part (Codex, PR 488)
        bad_bodies = ["garbage", f"next {FIRST + 4}", f"next 4294967x00 id {L} by 7", f"next {FIRST} id zz by 7",
                      f"next {FIRST} id {L[2:]} by 7", f"next {FIRST} id {L}", f"next {FIRST} id {L} by 7 extra",
                      f"next {FIRST} by", f"next {LIMIT + 1} id {L} by 7", f"next -1 id {L} by 7",
                      f"next 99999999999999999999 id {L} by 7",
                      f"next {FIRST} id {L} foo 7", f"next {FIRST} foo 7", f"next {FIRST} x by 7"]
        for b in bad_bodies:
            write(f"{work}/body", leases_lines(5, b))
            rc, so, se, out = run(src=f"{work}/body")
            assert rc == 1 and "cannot read the chosen" in se and not os.path.exists(out), (b, se)
            write(f"{work}/body", leases_lines(5, f"next {FIRST + 4} id {L} by 7", acc=(42, "6 " + b)))
            rc, so, se, out = run(src=f"{work}/body")
            assert rc == 1 and "cannot read the accepted" in se and not os.path.exists(out), (b, se)
            rc, so, se = ctl("witness-state", f"{work}/body")
            assert rc == 1 and "cannot read the accepted" in se, (b, so, se)
        # Codex's case: a malformed accepted counter above the floor
        write(f"{work}/body", leases_lines(5, f"next 4294967300 id {L} by 7", open_v=6,
                                           acc=(42, f"6 next 4294967x00 id {L} by 8")))
        rc, so, se, out = run(src=f"{work}/body", floor=4294967300)
        assert rc == 1 and not os.path.exists(out), (so, se)
        # versions: no room past 2^63; just below it the rewrite and two takes advance without wrapping
        for v in (2 ** 64 - 1, 2 ** 64 - 2, 2 ** 63):
            rc, so, se, out = run(version=v)
            assert rc == 1 and "below 2^63" in se and not os.path.exists(out), (v, se)
        rc, so, se, out = run(version=2 ** 64)
        assert rc == 2 and not os.path.exists(out), se
        print("refuse: OK")
    finally:
        shutil.rmtree(work, ignore_errors=True)


def rewrite():
    work = tempfile.mkdtemp(prefix="snc-refound-")
    try:
        other = ["chosen ha/0 4 1 2 3 x", "open ha/0 5", "promised ha/0 99", "accepted ha/0 98 5 1 2 3 y",
                 "chosen placement 1 some map", "open placement 2", "promised placement 0", "accepted placement 0 0 -"]
        src = f"{work}/in"
        write(src, other + leases_lines(7, f"next {FIRST + 5 * BLOCK} id {L} by 9", promised=77,
                                        acc=(76, f"8 next {FIRST + 6 * BLOCK} id {L} by 3")))
        rc, so, se = ctl("refound-state", src, f"{work}/out", "--from", L, "--lineage", L, "--new", NEW,
                         "--floor", FIRST + 100 * BLOCK, "--version", 20)
        assert rc == 0, se
        got = open(f"{work}/out").read().splitlines()
        want = other + [f"chosen leases 20 next {FIRST + 100 * BLOCK} id {NEW} by refound", "open leases 21",
                        "promised leases 0", "accepted leases 0 0 -"]
        assert sorted(got) == sorted(want), got
        s = state_of(f"{work}/out")
        assert s["id"] == NEW and int(s["next"]) == FIRST + 100 * BLOCK and s["accepted_next"] == "-", s
        assert so.split()[-1] == "sha256=" + s["sha256"], so
        # floor below the chosen next: the chosen next wins (max(N, F))
        rc, so, se = ctl("refound-state", src, f"{work}/out2", "--from", L, "--lineage", L, "--new", NEW,
                         "--floor", FIRST + 6 * BLOCK, "--version", 20)
        assert rc == 0 and int(state_of(f"{work}/out2")["next"]) == FIRST + 6 * BLOCK, se
        # a legacy file (one unnamed machine, read as ha/0)
        write(f"{work}/legacy", ["chosen 3 1 2 3 x", "open 4", "promised 5", "accepted 0 0 -"])
        rc, so, se = ctl("refound-state", f"{work}/legacy", f"{work}/out3", "--from", "0", "--lineage", L,
                         "--new", NEW, "--floor", FIRST, "--version", 2)
        assert rc == 0, se
        got = sorted(open(f"{work}/out3").read().splitlines())
        assert got == sorted(["chosen ha/0 3 1 2 3 x", "open ha/0 4", "promised ha/0 5", "accepted ha/0 0 0 -",
                              f"chosen leases 2 next {FIRST} id {NEW} by refound", "open leases 3",
                              "promised leases 0", "accepted leases 0 0 -"]), got
        # T9: empty body and pre-identity body need --from 0 with --lineage
        write(f"{work}/empty", [])
        rc, so, se = ctl("refound-state", f"{work}/empty", f"{work}/o4", "--from", L, "--lineage", L, "--new", NEW,
                         "--floor", FIRST, "--version", 1)
        assert rc == 1 and "not --from" in se, se
        rc, so, se = ctl("refound-state", f"{work}/empty", f"{work}/o4", "--from", "0", "--lineage", L, "--new",
                         NEW, "--floor", FIRST + BLOCK, "--version", 2)
        assert rc == 0 and int(state_of(f"{work}/o4")["next"]) == FIRST + BLOCK, se
        write(f"{work}/pre", leases_lines(2, f"next {FIRST + 9 * BLOCK} by 5"))
        rc, so, se = ctl("refound-state", f"{work}/pre", f"{work}/o5", "--from", "0", "--lineage", L, "--new", NEW,
                         "--floor", FIRST + BLOCK, "--version", 4)
        assert rc == 0 and int(state_of(f"{work}/o5")["next"]) == FIRST + 9 * BLOCK, se
        rc, so, se = ctl("refound-state", f"{work}/pre", f"{work}/o6", "--from", "0", "--lineage", "0", "--new", NEW,
                         "--floor", FIRST + BLOCK, "--version", 4)
        assert rc == 1 and "--lineage is 0" in se, se
        # --new random: odd, never the lineage
        rc, so, se = ctl("refound-state", src, f"{work}/o7", "--from", L, "--lineage", L, "--new", "random",
                         "--floor", FIRST + 6 * BLOCK, "--version", 20)
        assert rc == 0, se
        n = dict(kv.split("=", 1) for kv in so.split()[1:])["new"]
        assert int(n, 16) & 1 and n != L, so
        print("rewrite: OK")
    finally:
        shutil.rmtree(work, ignore_errors=True)


# ---------------------------------------------------------- real witnesses

def restored_case(name, restored, newest_down, keep_newer):
    """Takes, an older copy restored on `restored`, then the procedure."""
    work = tempfile.mkdtemp(prefix="snc-refound-")
    w = Witnesses(work)
    try:
        for i in range(3):
            w.start(i)
        lineage = w.ident_of(0)
        w.take()
        for i in range(3):
            w.stop(i)
            w.copy(i, "old")
            w.start(i)
        issued = [w.take() for _ in range(4)]
        for i in range(3):  # step 1
            w.stop(i)
        for i in range(3):
            w.copy(i, "newer")
        for i in restored:
            shutil.copy(f"{w.state(i)}.old", w.state(i))
        files = [w.state(i) for i in range(3) if keep_newer or i in restored or not newest_down]
        if keep_newer:
            files += [f"{w.state(i)}.newer" for i in range(3)]
        new, floor, version, sha, out = procedure(w, files, lineage, src=w.state(restored[0]))
        w.install(out, range(3))  # step 5
        for i in range(3):
            assert state_of(w.state(i))["sha256"] == sha
        up = [i for i in range(3) if not (newest_down and i not in restored)]
        for i in up:  # step 6
            w.start(i)
        check_members(w, new, up)
        again = [w.take() for _ in range(4)]
        for i in set(range(3)) - set(up):  # the newest comes back: it answers NEW and grants at or above F
            w.start(i)
            again.append(w.take(via=i))
        check_members(w, new)
        n = overlap(issued, again)
        low = min(b[0] for b in again)
        assert all(b[2] == new for b in again), again
        return n, low, floor
    finally:
        w.close()
        shutil.rmtree(work, ignore_errors=True)


def a1():
    n, low, floor = restored_case("a1", [0, 1, 2], False, True)
    assert n == 0 and low >= floor, (n, low, floor)
    print("a1: OK")


def a5():
    n, low, floor = restored_case("a5", [1, 2], True, True)
    assert n == 0 and low >= floor, (n, low, floor)
    print("a5: OK")


def limit():
    n, low, floor = restored_case("limit", [0, 1, 2], False, False)
    assert n > 0, "R1: with every newer copy lost, the issued blocks are not in F (stated limit)"
    print(f"limit: OK (R1 reproduced: {n} of 4 blocks reissued)")


def nearlimit():
    work = tempfile.mkdtemp(prefix="snc-refound-")
    w = Witnesses(work)
    try:
        for i in range(3):
            w.start(i)
        lineage = w.ident_of(0)
        for i in range(3):
            w.stop(i)
        v = 2 ** 63 - 1
        rc, line, err = ctl("refound-state", w.state(0), f"{work}/refound", "--from", lineage, "--lineage", lineage,
                            "--new", "random", "--floor", FIRST, "--version", v)
        assert rc == 0, err
        s = state_of(f"{work}/refound")
        assert int(s["chosen_version"]) == v and int(s["open"]) == v + 1, s
        w.install(f"{work}/refound", range(3))
        for i in range(3):
            w.start(i)
        a, b = w.take(), w.take()
        assert b[0] == a[1], (a, b)
        for i in range(3):
            w.stop(i)
        s = state_of(w.state(0))
        assert int(s["chosen_version"]) == v + 2 and int(s["open"]) == v + 3, s
        print("nearlimit: OK")
    finally:
        w.close()
        shutil.rmtree(work, ignore_errors=True)


def unreplaced():
    work = tempfile.mkdtemp(prefix="snc-refound-")
    w = Witnesses(work)
    try:
        for i in range(3):
            w.start(i)
        lineage = w.ident_of(0)
        issued = [w.take() for _ in range(3)]
        for i in range(3):
            w.stop(i)
        new, floor, version, sha, out = procedure(w, [w.state(i) for i in range(3)], lineage)
        w.install(out, [0, 1])
        for i in range(3):
            w.start(i)
        assert w.ident_of(2) == new  # it learns NEW from the others
        check_members(w, new)
        again = [w.take(via=2)] + [w.take() for _ in range(3)]
        w.stop(0)
        again += [w.take() for _ in range(3)]
        assert all(b[2] == new and b[0] >= floor for b in again) and overlap(issued, again) == 0, again
        for i in (1, 2):
            w.stop(i)
        for i in range(3):
            assert state_of(w.state(i))["id"] == new, i
        print("unreplaced: OK")
    finally:
        w.close()
        shutil.rmtree(work, ignore_errors=True)


def accepted():
    work = tempfile.mkdtemp(prefix="snc-refound-")
    w = Witnesses(work, debug=True)
    try:
        for i in range(3):
            w.start(i)
        lineage = w.ident_of(0)
        w.take()
        assert af.ask(w.ports[0], "DEBUG SKIP-COMMIT 1") == "OK"
        hidden = w.take(via=0)  # chosen; w1, w2 accept it without learning it
        for i in range(3):
            w.stop(i)
        s1 = state_of(w.state(1))
        assert s1["accepted_version"] != "-" and int(s1["accepted_next"]) == hidden[1], s1
        # the restored copies: w0 (which learned it) is lost; w1, w2 remain
        os.unlink(w.state(0))
        new, floor, version, sha, out = procedure(w, [w.state(1), w.state(2)], lineage, src=w.state(1))
        assert floor >= hidden[1] and version > int(s1["accepted_version"]), (floor, version, s1)
        assert state_of(out)["accepted_version"] == "-"
        w.install(out, [0, 2])  # w1 keeps its accepted old value
        for i in range(3):
            w.start(i)
        check_members(w, new)
        again = [w.take(via=1)] + [w.take() for _ in range(3)]
        assert all(b[2] == new and b[0] >= floor for b in again) and overlap([hidden], again) == 0, again
        for i in range(3):
            w.stop(i)
            assert state_of(w.state(i))["id"] == new, i
        print("accepted: OK")
    finally:
        w.close()
        shutil.rmtree(work, ignore_errors=True)


def lostcommit():
    work = tempfile.mkdtemp(prefix="snc-refound-")
    w = Witnesses(work, debug=True)
    try:
        for i in range(3):
            w.start(i)
        lineage = w.ident_of(0)
        w.take()
        for i in range(3):
            w.stop(i)
        new, floor, version, sha, out = procedure(w, [w.state(i) for i in range(3)], lineage)
        w.install(out, range(3))
        for i in range(3):
            w.start(i)
        first = w.take()
        assert af.ask(w.ports[0], "DEBUG SKIP-COMMIT 1") == "OK"
        x = w.take(via=0)
        w.stop(0)
        w.stop(1)  # a majority restarted (with w0 gone, w1 back on its own file)
        w.start(1)
        y = w.take()
        assert y[2] == new and y[0] >= x[1] and y[0] >= first[1] >= floor, (first, x, y)
        w.stop(2)
        w.start(2)
        w.start(0)
        z = w.take()
        assert z[2] == new and z[0] >= y[1], (y, z)
        print("lostcommit: OK")
    finally:
        w.close()
        shutil.rmtree(work, ignore_errors=True)


def inmemory():
    import re
    work = tempfile.mkdtemp(prefix="snc-refound-")
    w = Witnesses(work)
    nodes = []
    try:
        for i in range(3):
            w.start(i)
        ident = w.ident_of(0)
        blocks = []
        for shards in (2, 3):
            cli, adm = af.free_ports(2)
            p = af.Proc([str(a) for a in [f"{BUILD}/snc_server", "--port", cli, "--admin-port", adm,
                                          "--shards", shards, "--objects", 1000, "--leases", w.peers,
                                          "--lease-authority", ident]])
            nodes.append(p)
            assert af.wait_port(adm), p.text()
            got = []
            for verb in ("HEALTH", "STATUS"):
                m = re.search(r"leases=(\d+)-(\d+)", af.ask(adm, verb) or "")
                assert m, (verb, p.text())
                got.append((int(m.group(1)), int(m.group(2))))
            assert got[0] == got[1] and got[0][1] > got[0][0] >= FIRST, got
            blocks.append(got[0])
        after = w.take()
        assert blocks[1][0] == blocks[0][1] and after[0] == blocks[1][1], (blocks, after)
        print("inmemory: OK")
    finally:
        for p in nodes:
            p.stop()
        w.close()
        shutil.rmtree(work, ignore_errors=True)


def highwater():
    work = tempfile.mkdtemp(prefix="snc-refound-")
    w = Witnesses(work)
    try:
        for i in range(3):
            w.start(i)
        ident = w.ident_of(0)
        cli, adm = af.free_ports(2)
        d = f"{work}/node"
        p = af.Proc([str(a) for a in [f"{BUILD}/snc_server", "--data-dir", d, "--port", cli, "--admin-port", adm,
                                      "--shards", 2, "--objects", 1000, "--leases", w.peers,
                                      "--lease-authority", ident]])
        assert af.wait_port(adm), p.text()
        rc, out, err = ctl("high-water", d)
        assert rc == 1 and out == "" and "in use by a running engine" in err, (out, err)
        p.stop()
        rc, out, err = ctl("high-water", d)
        f = dict(kv.split("=", 1) for kv in out.split()[1:])
        assert rc == 0 and f["superblock"] == ident and f["file"] == "missing", (out, err)
        assert int(f["lease_lo"]) >= FIRST and int(f["high_water"]) == int(f["lease_hi"]) > int(f["lease_lo"]), out
        with open(f"{d}/lease_authority", "wb") as fh:
            fh.write(b"junk")
        rc, out, err = ctl("high-water", d)
        assert rc == 1 and out == "" and "lease_authority file" in err and "damaged" in err, (out, err)
        rc, out, err = ctl("high-water", f"{work}/nothing")
        assert rc == 1 and "cannot open" in err, (out, err)
        os.makedirs(f"{work}/empty")
        rc, out, err = ctl("high-water", f"{work}/empty")
        assert rc == 1 and "no valid superblock" in err, (out, err)
        print("highwater: OK")
    finally:
        w.close()
        shutil.rmtree(work, ignore_errors=True)


def node_args(w, d, ident, extra=()):
    cli, adm = af.free_ports(2)
    return adm, [str(a) for a in [f"{BUILD}/snc_server", "--data-dir", d, "--port", cli, "--admin-port", adm,
                                  "--shards", 2, "--objects", 1000, "--leases", w.peers,
                                  "--lease-authority", ident, *extra]]


def procedure_case():
    import re
    work = tempfile.mkdtemp(prefix="snc-refound-")
    w = Witnesses(work)
    nodes = []
    try:
        for i in range(3):
            w.start(i)
        lineage = w.ident_of(0)
        for i in range(3):
            w.stop(i)
            w.copy(i, "old")
            w.start(i)
        d = f"{work}/node"
        adm, args = node_args(w, d, lineage)
        for _ in range(3):  # three starts, three blocks
            p = af.Proc(args)
            nodes.append(p)
            assert af.wait_port(adm), p.text()
            p.stop()
        for i in range(3):  # step 1, and the restore
            w.stop(i)
            shutil.copy(f"{w.state(i)}.old", w.state(i))
        # Step 3: the directory and every state file (only the restored copies survive) read stopped.
        rc, out, err = ctl("high-water", d)
        hwf = dict(kv.split("=", 1) for kv in out.split()[1:])
        assert rc == 0 and hwf["superblock"] == lineage and hwf["file"] == "missing", (out, err)
        files = [w.state(i) for i in range(3)]
        states = [state_of(f) for f in files]
        floor = max([FIRST, int(hwf["high_water"])] + [int(s["next"]) for s in states])
        version = 1 + max(max(int(s["chosen_version"]), int(s["open"])) for s in states)
        out_file = f"{work}/refound"
        rc, line, err = ctl("refound-state", files[0], out_file, "--from", lineage, "--lineage", lineage,
                            "--new", "random", "--floor", floor, "--version", version)
        assert rc == 0, err
        new = dict(kv.split("=", 1) for kv in line.split()[1:])["new"]
        w.install(out_file, range(3))
        for i in range(3):
            w.start(i)
        check_members(w, new)
        # Without the rebind the node refuses NEW; with it, it starts and takes a block >= F.
        adm, args = node_args(w, d, new)
        p = af.Proc(args)
        nodes.append(p)
        assert p.p.wait(timeout=60) != 0 and p.wait_for(NOT_DIRS, 10), p.text()  # the reader may lag the exit
        adm, args = node_args(w, d, new, ["--rebind-authority", f"{lineage}:{new}@{floor}"])
        p = af.Proc(args)
        nodes.append(p)
        assert af.wait_port(adm), p.text()
        m = re.search(r"leases=(\d+)-(\d+)", af.ask(adm, "STATUS") or "")
        assert m and int(m.group(1)) >= floor, (m and m.group(0), floor)
        p.stop()
        rc, out, err = ctl("high-water", d)
        assert f"superblock={new}" in out, out
        print("procedure: OK")
    finally:
        for p in nodes:
            p.stop()
        w.close()
        shutil.rmtree(work, ignore_errors=True)


def rebindflag():
    import subprocess
    work = tempfile.mkdtemp(prefix="snc-refound-")
    try:
        base = [f"{BUILD}/snc_server", "--port", af.free_ports(1)[0]]
        for extra in (["--rebind-authority", "a1:b2@4294967295"], ["--rebind-authority", "a1:a1@4294967296"],
                      ["--rebind-authority", "0:b2@4294967296"], ["--rebind-authority", "a1b2@4294967296"],
                      ["--rebind-authority", "-1:b2@4294967296"], ["--rebind-authority", "a1:b2@"],
                      ["--rebind-authority", "a1:b2@4294967296", "--lease-authority", "b2"],
                      ["--rebind-authority", "a1:b2@4294967296", "--data-dir", f"{work}/d"],
                      ["--rebind-authority", "a1:b2@4294967296", "--data-dir", f"{work}/d", "--lease-authority", "c3"]):
            r = subprocess.run([str(a) for a in base + extra], capture_output=True, text=True, timeout=20)
            assert r.returncode == 2 and "--rebind-authority" in r.stderr, (extra, r.returncode, r.stderr)
        # The value checks themselves, with --data-dir and --lease-authority NEW given (Duet, PR 495); a zero NEW
        # has no valid --lease-authority, so that case names b2.
        for spec, auth in (("a1:b2@4294967295", "b2"), ("a1:a1@4294967296", "a1"), ("0:b2@4294967296", "b2"),
                           ("a1:0@4294967296", "b2")):
            extra = ["--rebind-authority", spec, "--data-dir", f"{work}/d", "--lease-authority", auth]
            r = subprocess.run([str(a) for a in base + extra], capture_output=True, text=True, timeout=20)
            assert r.returncode == 2 and "takes OLD:NEW@F" in r.stderr, (extra, r.returncode, r.stderr)
        assert not os.path.exists(f"{work}/d")
        print("rebindflag: OK")
    finally:
        shutil.rmtree(work, ignore_errors=True)


def a3():
    work = tempfile.mkdtemp(prefix="snc-refound-")
    w = Witnesses(work)
    try:
        for i in range(3):
            w.start(i)
        lineage = w.ident_of(0)
        w.take()
        for i in range(3):
            w.stop(i)
            w.copy(i, "old")
            w.start(i)
        w.stop(2)
        issued = [w.take() for _ in range(4)]
        for i in (0, 1):  # step 1; w2 missed the takes, w1 is restored, w0 (newest) stays down
            w.stop(i)
        shutil.copy(f"{w.state(1)}.old", w.state(1))
        new, floor, _, sha, out = procedure(w, [w.state(i) for i in range(3)], lineage, src=w.state(1))
        w.install(out, range(3))
        for i in range(3):
            assert state_of(w.state(i))["sha256"] == sha
        for i in (1, 2):
            w.start(i)
        check_members(w, new, (1, 2))
        again = [w.take() for _ in range(4)]
        w.start(0)
        check_members(w, new)
        again.append(w.take(via=0))
        assert overlap(issued, again) == 0 and all(b[2] == new and b[0] >= floor for b in again), (issued, again, floor)
        print("a3: OK")
    finally:
        w.close()
        shutil.rmtree(work, ignore_errors=True)


def acked(cli, n=8):
    import struct
    out = []
    for _ in range(n):
        args = struct.pack("<qQBB6s64s96s", 1000, 1, 1, 1, b"", b"e", b"n")
        st, _, oid, _ = fc.request(cli, 2, fc.ACCOUNT, b"\0" * 16, args)
        assert st == fc.OK, st
        out.append(bytes(oid))
    return out


def lease_of(oid):
    return int.from_bytes(oid[:8], "little") & LIMIT


class Node:
    def __init__(self, w, ident, extra, d=None, uuid=None, rebind=None, port=None):
        self.cli, self.adm = af.free_ports(2)
        self.cli = port or self.cli
        args = [f"{BUILD}/snc_server", "--port", self.cli, "--admin-port", self.adm, "--objects", 10000,
                "--leases", w.peers, "--lease-authority", ident, *extra]
        if d:
            args += ["--data-dir", d] + (["--space-uuid", uuid] if uuid else [])
        if "--cluster" not in extra:
            args += ["--shards", 2]
        if rebind:
            args += ["--rebind-authority", "%s:%s@%d" % rebind]
        self.proc = af.Proc([str(a) for a in args])
        w.all.append(self.proc)

    def up(self):
        assert af.wait_port(self.adm, 30) and af.wait_port(self.cli, 30), self.proc.text()
        return self

    def uuid(self):
        return re.search(r"uuid=(\w+)", af.ask(self.adm, "HEALTH") or "").group(1)

    def refused(self, why):
        assert self.proc.p.wait(timeout=60) != 0 and self.proc.wait_for(re.escape(why), 10), self.proc.text()


def check_new(before, after, floor):
    assert not set(before) & set(after) and len(set(after)) == len(after), "an acked ID minted again"
    assert min(lease_of(x) for x in after) >= floor, ([hex(lease_of(x)) for x in after], floor)


def n2_case(read_primary):
    work = tempfile.mkdtemp(prefix="snc-refound-")
    w = Witnesses(work)
    try:
        for i in range(3):
            w.start(i)
        lineage = w.ident_of(0)
        for i in range(3):
            w.stop(i)
            w.copy(i, "old")
            w.start(i)
        repl = af.free_ports(1)[0]
        p = Node(w, lineage, ["--accept-acked-write-loss", "--replica-of", f"127.0.0.1:{repl}", "--async-replica"], f"{work}/p").up()
        uuid = p.uuid()
        s = Node(w, lineage, ["--standby", repl], f"{work}/s", uuid).up()
        t_end = time.time() + 30
        while not os.path.exists(f"{work}/s/lease_authority") and time.time() < t_end:
            time.sleep(0.05)
        assert os.path.exists(f"{work}/s/lease_authority"), s.proc.text() + "\n---\n" + p.proc.text()
        s.proc.stop()
        ids = acked(p.cli)
        p.proc.stop()
        for i in range(3):
            w.stop(i)
            shutil.copy(f"{w.state(i)}.old", w.state(i))
        dirs = [f"{work}/s"] + ([f"{work}/p"] if read_primary else [])
        new, floor = refound(w, lineage, dirs)
        Node(w, new, ["--standby", repl], f"{work}/s", uuid).refused(NOT_DIRS)
        s = Node(w, new, ["--standby", repl], f"{work}/s", uuid, (lineage, new, floor)).up()
        r = af.ask(s.adm, "PROMOTE")
        assert r == "OK", (r, s.proc.text())
        assert s.proc.wait_for("promoted to primary", 30), s.proc.text()
        again = acked(s.cli)
        if read_primary:
            check_new(ids, again, floor)
        else:
            assert set(again) == set(ids), "R1: the left-out primary's acked IDs are not in F (stated limit)"
    finally:
        w.close()
        shutil.rmtree(work, ignore_errors=True)


def n2():
    n2_case(True)
    print("n2: OK")


def n2lost():
    n2_case(False)
    print("n2lost: OK (R1 reproduced: 8 of 8 acked IDs reissued)")


def n4_case(running):
    work = tempfile.mkdtemp(prefix="snc-refound-")
    w = Witnesses(work)
    try:
        for i in range(3):
            w.start(i)
        lineage = w.ident_of(0)
        for i in range(3):
            w.stop(i)
            w.copy(i, "old")
            w.start(i)
        r1, r2 = af.free_ports(2)
        a_args = ["--accept-acked-write-loss", "--replica-of", f"127.0.0.1:{r1}", "--async-replica"]
        a = Node(w, lineage, a_args, f"{work}/a").up()
        ids = acked(a.cli)
        if not running:
            a.proc.stop()
        for i in range(3):
            w.stop(i)
            shutil.copy(f"{w.state(i)}.old", w.state(i))
        if running:  # mints on through the restore, stopped at step 2
            ids += acked(a.cli)
            a.proc.stop()
        new, floor = refound(w, lineage, [f"{work}/a"])
        b = Node(w, new, ["--accept-acked-write-loss", "--replica-of", f"127.0.0.1:{r2}", "--async-replica"], f"{work}/b").up()
        Node(w, new, a_args, f"{work}/a").refused(NOT_DIRS)
        a = Node(w, new, a_args, f"{work}/a", rebind=(lineage, new, floor)).up()
        again = acked(b.cli) + acked(a.cli) + acked(b.cli)
        check_new(ids, again, floor)
    finally:
        w.close()
        shutil.rmtree(work, ignore_errors=True)


def n4a():
    n4_case(False)
    print("n4a: OK")


def n4b():
    n4_case(True)
    print("n4b: OK")


def n5():
    work = tempfile.mkdtemp(prefix="snc-refound-")
    w = Witnesses(work)
    try:
        for i in range(3):
            w.start(i)
        lineage = w.ident_of(0)
        for i in range(3):
            w.stop(i)
            w.copy(i, "old")
            w.start(i)
        l0, l1, c0, c1 = af.free_ports(4)
        cluster = f"127.0.0.1:{l0}:1:{c0},127.0.0.1:{l1}:1:{c1}"

        def group(g, ident, d=None, rebind=None):
            return Node(w, ident, ["--cluster", cluster, "--group", g, "--member", 0, "--shards", 1,
                                "--links-generation-file", f"{work}/gen{g}"], d, rebind=rebind, port=(c0, c1)[g])
        g1 = group(1, lineage, f"{work}/g1").up()
        g0 = group(0, lineage).up()  # the in-memory grant is the newest: only its STATUS block puts F above it
        ids = acked(g0.cli, 64) + acked(g1.cli, 64)
        held = status_block(g0.adm)
        assert held and held[0] >= FIRST, g0.proc.text()
        end = held[1]
        for i in range(3):  # step 1, the restore; step 2: the in-memory block read, every node stopped
            w.stop(i)
            shutil.copy(f"{w.state(i)}.old", w.state(i))
        g0.proc.stop()
        g1.proc.stop()
        assert end > high_water(f"{work}/g1", lineage) and all(end > int(state_of(w.state(i))["next"]) for i in range(3))
        new, floor = refound(w, lineage, [f"{work}/g1"], [held])
        assert floor == end, (floor, end)
        g0 = group(0, new).up()
        group(1, new, f"{work}/g1").refused(NOT_DIRS)
        g1 = group(1, new, f"{work}/g1", (lineage, new, floor)).up()
        check_new(ids, acked(g0.cli, 64) + acked(g1.cli, 64), floor)
        print("n5: OK")
    finally:
        w.close()
        shutil.rmtree(work, ignore_errors=True)


def emptybackup():
    work = tempfile.mkdtemp(prefix="snc-refound-")
    w, other = Witnesses(work), Witnesses(f"{work}/o")
    os.makedirs(f"{work}/o")
    try:
        for i in range(3):
            w.start(i)
            other.start(i)
        for i in range(3):
            w.stop(i)
            w.copy(i, "empty")
            w.start(i)
        e = state_of(f"{w.state(0)}.empty")
        assert e["chosen_version"] == "0" and e["id"] == "0" * 16, e
        lineage = w.ident_of(0)
        d, f = f"{work}/node", f"{work}/foreign"
        node = Node(w, lineage, [], d).up()
        ids = acked(node.cli)
        node.proc.stop()
        Node(other, other.ident_of(0), [], f).up().proc.stop()
        for i in range(3):
            w.stop(i)
            shutil.copy(f"{w.state(i)}.empty", w.state(i))
        new, floor = refound(w, lineage, [d], backup_id="0")
        Node(w, new, [], f, rebind=(lineage, new, floor)).refused("records another lease authority")
        n = Node(w, new, [], d, rebind=(lineage, new, floor)).up()
        check_new(ids, acked(n.cli), floor)
        print("emptybackup: OK")
    finally:
        w.close()
        other.close()
        shutil.rmtree(work, ignore_errors=True)


def holder():
    """T13's second half: an expected in-memory holder that reports nothing
    refuses the refound when only stale witness copies remain; with its
    STATUS block, or a newer witness copy declared to cover it, it goes on."""
    for case in ("lost", "read", "covered"):
        work = tempfile.mkdtemp(prefix="snc-refound-")
        w = Witnesses(work)
        try:
            for i in range(3):
                w.start(i)
            lineage = w.ident_of(0)
            for i in range(3):
                w.stop(i)
                w.copy(i, "old")
                w.start(i)
            g = Node(w, lineage, []).up()
            ids = acked(g.cli)
            held = status_block(g.adm) if case == "read" else None
            g.proc.stop()
            for i in range(3):
                w.stop(i)
                w.copy(i, "newer")
                shutil.copy(f"{w.state(i)}.old", w.state(i))
            files = [w.state(i) for i in range(3)] + ([f"{w.state(i)}.newer" for i in range(3)] if case == "covered" else [])
            if case == "lost":
                before = [state_of(w.state(i))["sha256"] for i in range(3)]
                try:
                    refound(w, lineage, holders=[held])
                    raise AssertionError("refound went on without the holder's block")
                except Refused:
                    pass
                assert not os.path.exists(f"{work}/refound") and [state_of(w.state(i))["sha256"] for i in range(3)] == before
                continue
            new, floor = refound(w, lineage, holders=[held], files=files, covered=case == "covered")
            check_new(ids, acked(Node(w, new, []).up().cli), floor)
        finally:
            w.close()
            shutil.rmtree(work, ignore_errors=True)
    print("holder: OK")


SCENARIOS = {"refuse": refuse, "rewrite": rewrite, "a1": a1, "a5": a5, "limit": limit,
             "nearlimit": nearlimit, "unreplaced": unreplaced, "accepted": accepted, "lostcommit": lostcommit,
             "inmemory": inmemory, "highwater": highwater, "procedure": procedure_case,
             "rebindflag": rebindflag, "a3": a3, "n2": n2, "n2lost": n2lost, "n4a": n4a, "n4b": n4b, "n5": n5,
             "emptybackup": emptybackup, "holder": holder}

if __name__ == "__main__":
    for name in ONLY or SCENARIOS:
        SCENARIOS[name]()
