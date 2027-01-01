#!/usr/bin/env python3
"""A slot move whose driver dies after a step while a node fails, with real servers under transfers (docs/MIGRATION.md).

The scenarios of tests/test_migrate.cpp, which runs the C++ engine in processes of its own. Each has three witnesses, two
groups of a primary and a standby, and a slot of the first one with most of its accounts. The driver stops after a step,
something fails, and a second driver goes on or gives the move up. Then: no two groups ever served the slot, every
acknowledged transfer is there once, nothing is left unsettled, and each late request of the first driver is refused.

Usage: test_move_failover.py BUILD [STEP/FAILURE[/abort|/back]...]
  STEP     prepared copying copied sealed staged committed activated
  FAILURE  driver src-primary dst-primary src-standby dst-standby witness src-restart dst-restart
  busy     a slot goes to and fro while clients write to it; the longest time without an accepted write is printed
  frozen   a primary stands still with requests in its sockets, its standby takes over, it goes on, the slot moves
  no-room  the destination has no memory for the copy
A part of a name runs every scenario that has it."""
import concurrent.futures
import os
import resource
import shutil
import signal
import socket
import struct
import sys
import tempfile
import threading
import time
import traceback

PARTS = sys.argv[2:]
del sys.argv[2:]  # the modules below read them too
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_fail_closed as fc  # noqa: E402
import test_xnode_proc as xp  # noqa: E402

STEPS = ["prepared", "copying", "copied", "sealed", "staged", "committed", "activated"]
FAILURES = ["driver", "src-primary", "src-standby", "dst-primary", "dst-standby", "witness", "src-restart", "dst-restart"]
ALL = [f"{s}/{f}" for f in FAILURES for s in STEPS] + [f"{s}/driver/abort" for s in STEPS] + [
    "sealed/src-primary/abort", "staged/dst-primary/abort", "committed/driver/back"]
ALONE = ["busy", "frozen", "no-room"]
LANES = 3
UP = ("p", "n")


class Watch:
    """Asks a node of one group, one of the other and the first again: all three serving is two owners.

    On connections that stay, and a node that refuses one is asked again after 20 ms: one for each request filled a CI
    runner's connection table (nf_conntrack)."""

    def __init__(self, c, slot):
        self.c, self.slot, self.rounds, self.epoch, self.bad, self.over = c, slot, 0, 0, None, False
        self.kept, self.later = {}, {}
        self.t = threading.Thread(target=self.run, daemon=True)
        self.t.start()

    def ask(self, k):
        if time.monotonic() < self.later.get(k, 0):
            return []
        try:
            if k not in self.kept:
                s = socket.create_connection(("127.0.0.1", self.c.admin[k]), 1)
                s.sendall(b"KEEP 1\n")
                self.kept[k] = s, s.makefile("rwb")
                assert self.kept[k][1].readline() in (b"OK keep\n", b"")
            f = self.kept[k][1]
            f.write(f"K 1 MOVE INFO {self.slot}\n".encode())
            f.flush()
            line = f.readline()
            if line:
                return line.decode().split()[1:]
        except OSError:
            pass
        if k in self.kept:
            self.kept.pop(k)[0].close()
        self.later[k] = time.monotonic() + 0.02
        return []

    def serving(self, group):
        found = []
        for k in (2 * group + 1, 2 * group + 2):
            r = self.ask(k)
            if r[:1] == ["INFO"]:
                self.epoch = max(self.epoch, int(r[10]))
                found += [k] * (r[8] == "1")
        return found

    def run(self):
        group, last = 0, []
        while not self.over and not self.bad:
            a = self.serving(group)
            if last and a and set(last[0]) & set(a) and last[1]:
                self.bad = f"nodes {a} and {last[1]} serve slot {self.slot}"
            last = [last[1] if last else [], a]
            group = 1 - group
            self.rounds += 1


def scenario(name, work):
    step, failure, *then = name.split("/")
    at = STEPS.index(step)
    committed = at >= 5
    # A primary goes on alone only where its standby is the one that fails, so a promoted standby has all it acknowledged.
    alone = failure.endswith(("-standby", "-restart"))
    c = xp.XCluster(work, extra={} if alone else {k: ["--replica-timeout-ms", "0"] for k in (1, 3)})
    load = watch = None
    try:
        ids, slot = xp.tbm.make(c, 48, 24)
        src = xp.tbm.owner_primary(c, slot)
        to = 1 - c.group_of(src)
        dst = 2 * to + 1
        load = xp.Load(c, ids, 7, threads=2, depth=2, port=c.client[dst])
        watch = Watch(c, slot)
        time.sleep(0.7)
        out, err = c.ctl("move", "--stop-after", step, slot, to)
        assert out == f"STOPPED {step}", out + err
        a, b = c.info(src, slot), c.info(dst, slot)
        assert a["phase"] == (2 if at >= 3 else 0), a
        assert b["phase"] in ([0], [3], [3, 1], [1])[max(0, at - 3)], b
        assert max(a["map_epoch"], b["map_epoch"]) <= (2 if committed else 1), (a, b)
        by, auth = (a if at >= 3 else None), c.ask(src, "MOVE ROLE").split()[3]

        group = {"src": src, "dst": dst}.get(failure[:3])
        now = {c.group_of(src): src, c.group_of(dst): dst}
        if failure.endswith("-primary"):
            c.kill(group)
            c.failover(group, c.peer(group))
            now[c.group_of(group)] = c.peer(group)
        elif failure.endswith("-standby"):
            c.kill(c.peer(group))
        elif failure == "witness":
            c.witness[0].kill()
            c.witness[0].wait()
        elif failure.endswith("-restart"):
            c.control_down()
            c.kill(group)
            c.start(group)
            assert c.server[group].wait(60) != 0
            said = open(f"{work}/n{group}.log").read()
            assert "no mint lease block" in said, said[-2000:]
            c.control_up()
            c.start(group)
            fc.wait(lambda: c.role(group) in UP, f"node {group} back", 60)
            i = c.info(group, slot)
            serves = at < 3 if group == src else i["phase"] == 1 and i["map_epoch"] >= 2
            assert i["serving"] == serves, i

        owner = to
        if "abort" in then:
            out, err = c.ctl("move", "--abort", slot)
            if committed:
                assert out == "NO committed", out + err
                out, err = c.ctl("move", slot, to)
                assert out == "DONE", out + err
            else:
                assert out == "ABORTED", out + err
                owner = c.group_of(src)
        else:
            out, err = c.ctl("move", slot, to)
            assert out == "DONE", out + err
        epoch = 1 + (owner == to)
        src_now, dst_now = now[c.group_of(src)], now[to]
        if by:
            mid = f"{by['move']:x}"
            for k, line in ((src_now, f"MOVE SEAL {slot} {mid} {to} 2 authority={auth}"),
                            (dst_now, f"MOVE STAGE {slot} {mid} {1 - to} 2 authority={auth} 0 0 0 0"),
                            (dst_now, f"MOVE STAGE {slot} {mid} {1 - to} 2 authority={auth} 1 0 0 0")):
                said = c.ask(k, line, 15)
                assert said and said.startswith("NO "), (line, said)
        if "back" in then:
            out, err = c.ctl("move", slot, 1 - to)
            assert out == "DONE", out + err
            owner, epoch = 1 - to, epoch + 1

        s, res = load.wait(), {}
        assert s["rc"] == 0 and int(s["acked"]) > 0, s
        settled = xp.tbm.settle_and_check(c, ids, res)
        assert settled, res
        fc.wait(lambda: all(c.info(k, slot)["map_epoch"] == epoch for k in now.values()), f"epoch {epoch} everywhere")
        for g, k in now.items():
            i = c.info(k, slot)
            assert i["serving"] == (g == owner), (k, i)
            assert i["live_count"] >= 24 if g == owner else i["phase"] == 2 or owner != to, (k, i)
            other = c.peer(k)
            ahead = "(a primary crash lost them after shipping): reseed it" in open(f"{work}/n{k}.log").read()
            if c.server[other].poll() is None and not ahead:
                fc.wait(lambda: c.info(other, slot)["phase"] == i["phase"], f"node {other} holds what {k} does")
                assert c.info(other, slot)["serving"] == 0
        watch.over = True
        watch.t.join()
        assert not watch.bad, watch.bad
        assert 1 <= watch.epoch <= epoch and watch.rounds > 20, (watch.epoch, watch.rounds)
        return f"{s['acked']} transfers acknowledged, {s['unknown']} in doubt, {watch.rounds} looks"
    finally:
        if watch:
            watch.over = True
        if load:
            load.stop()
        c.stop()


def busy(c, watch):
    ids, slot = c.create(1, 1, in_slot=2000)
    watch(slot)
    at, taken, over, lost = [1], [], threading.Event(), []

    def write(i):
        while not over.is_set():
            st = fc.deposit(c.client[at[0]], i, 1)
            if st == fc.OK:
                taken.append((time.monotonic(), i))
            elif st in (fc.E_MOVED, fc.E_MIGRATING):
                at[0] = 4 - at[0] if st == fc.E_MOVED else at[0]
                time.sleep(0.001)
            else:
                lost.append(st)

    writers = [threading.Thread(target=write, args=(i,)) for i in ids[:4]]
    for w in writers:
        w.start()
    for n in range(6):
        time.sleep(0.3)
        out, err = c.ctl("move", slot, 1 - n % 2)
        assert out == "DONE", out + err
    time.sleep(0.3)
    over.set()
    for w in writers:
        w.join()
    assert not lost, lost[:5]
    for i in ids:
        assert fc.balance(c.client[1], i) == (fc.OK, 1000000 + sum(i == j for _, j in taken)), i
    gap = max(b[0] - a[0] for a, b in zip(taken, taken[1:]))
    return f"6 moves of {len(ids)} accounts, {len(taken)} writes taken, never {gap * 1000:.0f} ms without one"


def frozen(c, watch):
    ids, slot = c.create(1, 1, in_slot=40)
    watch(slot)
    old, new = 1, 2
    fc.wait(lambda: c.caught_up(new, slot, len(ids)), "the standby caught up")
    asked = []
    for i in ids:  # each in use before the next: with TLS the server has to answer first
        s = socket.create_connection(("127.0.0.1", c.client[old]))
        s.sendall(struct.pack("<IBBHIIQ16sQ", 48, 1, 0, 0, fc.OP_GET_BALANCE, 0, 1, fc.oid_bytes(i), 0))
        assert s.recv(64)
        asked.append(s)
    c.server[old].send_signal(signal.SIGSTOP)
    tasks = f"/proc/{c.server[old].pid}/task"
    fc.wait(lambda: all("\nState:\tT" in open(f"{tasks}/{t}/status").read() for t in os.listdir(tasks)), "it stands still")
    for s, i in zip(asked, ids):
        args = struct.pack("<qQ", 5, 1)
        s.sendall(struct.pack("<IBBHIIQ16sQ", 48 + len(args), 1, 0, 0, fc.OP_DEPOSIT, 0, 1, fc.oid_bytes(i), 0) + args)
    c.failover(old, new)
    assert all(fc.deposit(c.client[new], i, 7) == fc.OK for i in ids[:5])
    c.server[old].send_signal(signal.SIGCONT)
    said = []
    for s in asked:
        s.settimeout(3)
        try:
            r = s.recv(48)
        except OSError:
            r = b""
        said.append(struct.unpack_from("<H", r, 6)[0] if len(r) == 48 else None)
    assert fc.OK not in said, said
    fc.wait(lambda: c.role(old) == "f", "the old primary says that it was replaced")
    out, err = c.ctl("move", slot, 1)
    assert out == "DONE", out + err
    assert all(fc.deposit(c.client[3], i, 11) == fc.OK for i in ids[:5])
    for n, i in enumerate(ids):
        assert fc.balance(c.client[3], i) == (fc.OK, 1000000 + 18 * (n < 5)), i
    return f"{len(ids)} requests were waiting, answered {sorted(set(map(str, said)))}"


def no_room(c, watch):
    ids, slot = c.create(1, 1, in_slot=5000)
    watch(slot)
    pid = c.server[3].pid
    size = int(open(f"/proc/{pid}/statm").read().split()[0]) * 4096
    resource.prlimit(pid, resource.RLIMIT_AS, (size, resource.RLIM_INFINITY))
    out, err = c.ctl("move", slot, 1)
    went_on = out == "DONE"
    if c.server[3].poll() is not None:
        c.failover(3, 4)
        what, new = "the destination ended", 4
    else:
        resource.prlimit(pid, resource.RLIMIT_AS, (resource.RLIM_INFINITY, resource.RLIM_INFINITY))
        what, new = f"the destination answered, and the driver said {(out or err)[:80]!r}", 3
    if not went_on:
        out, err = c.ctl("move", slot, 1)
        assert out == "DONE", out + err
    for i in ids[::50]:
        assert fc.balance(c.client[new], i) == (fc.OK, 1000000), i
    assert c.info(new, slot)["live_count"] == len(ids)
    return f"{len(ids)} accounts: {what}"


def alone(name, work):
    c, watches = xp.XCluster(work, extra={k: ["--replica-timeout-ms", "0"] for k in (1, 3)}), []
    try:
        said = globals()[name.replace("-", "_")](c, lambda slot: watches.append(Watch(c, slot)))
        for w in watches:
            w.over = True
            w.t.join()
            assert not w.bad and w.epoch and w.rounds > 20, (w.bad, w.epoch, w.rounds)
        return said
    finally:
        for w in watches:
            w.over = True
        c.stop()


def run(name):
    work = tempfile.mkdtemp(prefix="snc-mf-")
    since = time.time()
    try:
        said = (alone if name in ALONE else scenario)(name, work)
    except BaseException:
        print(f"{name}: FAILED; logs in {work}\n{traceback.format_exc()}", flush=True)
        return False
    shutil.rmtree(work)
    print(f"{name}: right ({said}; {time.time() - since:.0f} s)", flush=True)
    return True


def main():
    todo = [n for n in ALL + ALONE if not PARTS or any(p in n for p in PARTS)]
    assert todo, PARTS
    with concurrent.futures.ThreadPoolExecutor(LANES) as lanes:
        right = sum(lanes.map(run, todo))
    print(f"test_move_failover: {right} of {len(todo)} right", flush=True)
    return right != len(todo)


if __name__ == "__main__":
    sys.exit(main())
