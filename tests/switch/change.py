#!/usr/bin/env python3
"""Gate 2 of docs/RUST_DEFAULT_PLAN.md: a cluster under load changes from one engine to another and back, one process at a
time, while slots move; then check.py judges the clients' logs.

  change.py A_BUILD B_BUILD [--shape cluster|pair|single] [--rounds N] [--seed N] [--keep DIR]

Each build is a directory with snc_server, snc_witness and snc_ctl. One round goes from A to B and back. Every second one
is broken off again and again: a process is killed in the middle of a slot move, of a takeover, or of its own recovery, and
goes on with the other engine. Exit: as check.py."""
import argparse
import os
import random
import shutil
import signal
import sys
import tempfile
import time
import traceback
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check  # noqa: E402
import load  # noqa: E402
from cluster import Cluster, wait  # noqa: E402

STEPS = ["prepared", "copying", "copied", "sealed", "staged", "committed", "activated"]


class Change:
    def __init__(self, c, seed):
        self.c, self.r, self.t0 = c, random.Random(f"change {seed}"), time.time()
        self.need = {"operations": 0, "moves": 0, "takeovers": 0, "changes": 0, "faults": 0}

    def say(self, what):
        print(f"[{time.time() - self.t0:7.1f}] {what}", flush=True)

    def reached(self, what):
        self.need[what] += 1
        self.c.log("reached", load.now(), what)

    def takeover(self, k, before):
        now = self.c.primary(self.c.group(k))
        if before == k and now != k:
            self.reached("takeovers")
        return now

    def change(self, k, to):
        """A node stops, as an operator or a fault stops it, and goes on with the other engine on the same directory."""
        c, g = self.c, self.c.group(k)
        was = c.primary(g)
        how = self.r.choice([signal.SIGTERM, signal.SIGKILL])
        c.stop(f"n{k}", how)
        if was == k and c.pair and self.r.random() < 0.6:
            # None takes over if the last word of node k was a NOT READY.
            wait(lambda: c.serves(c.peer(k)) or c.record(g)[::2] == (k, False), f"node {c.peer(k)} takes over")
        t = time.time()
        c.bring_up(k, to)
        self.say(f"node {k} ({'primary' if was == k else 'standby'}, {how.name}) goes on as {to}: group {g} ready after "
                 f"{time.time() - t:.1f} s, node {self.takeover(k, was)} serves")
        self.reached("changes")

    def witness(self, i, to):
        self.c.stop(f"w{i}", self.r.choice([signal.SIGTERM, signal.SIGKILL]))
        self.c.witness(i, to)
        self.reached("changes")
        self.say(f"witness {i} goes on as {to}")

    def move(self, stop_after=None):
        c, slot = self.c, self.r.choice(self.c.slots)
        owner = c.placement()["slots"][slot]
        to = 1 - owner
        if stop_after:
            return slot, owner, to, c.ctl("--placement-v2", "move", "--stop-after", stop_after, slot, to, ok="STOPPED")
        t, out = time.time(), c.ctl("--placement-v2", "move", slot, to)
        c.moved(slot, out)
        self.need["moves"] += 1
        self.say(f"slot {slot} goes from group {owner} to {to} in {time.time() - t:.1f} s")

    # ---- broken off ----

    def either(self):
        return self.r.choice(sorted(self.c.engines))

    def in_a_move(self):
        c, step = self.c, self.r.choice(STEPS)
        slot, owner, to, _ = self.move(step)
        k = self.r.choice([k for g in (owner, to) for k in c.members[g]])
        was = c.primary(c.group(k))
        c.stop(f"n{k}")
        # The next driver comes before or after that node is back; it can't end before, if it needs its group's two copies.
        if self.r.random() < 0.5:
            c.bring_up(k, self.either())
        with ThreadPoolExecutor(1) as pool:
            move = pool.submit(c.ctl, "--placement-v2", "move", slot, to, ok="")
            time.sleep(self.r.uniform(0, 1))
            c.bring_up(k, self.either())
            out = move.result()
        assert out.startswith(("DONE", "ABORTED")), out
        c.moved(slot, out)
        self.need["moves"] += out == "DONE"
        self.takeover(k, was)
        self.reached("faults")
        self.say(f"node {k} killed in a move of slot {slot} after '{step}': {out}")

    def in_a_takeover(self):
        c, g = self.c, self.r.randrange(len(self.c.members))
        k = c.primary(g)
        peer = c.peer(k)
        c.stop(f"n{k}")
        pause = self.r.uniform(0.9, 1.6)  # the witnesses promote after 1 s
        time.sleep(pause)
        said = c.health(peer).get("role")
        c.stop(f"n{peer}")
        t = time.time()
        c.bring_up(k, self.either)
        self.takeover(k, k)
        self.reached("faults")
        self.say(f"node {k} killed, and after {pause:.2f} s node {peer} too (role {said}): node {c.primary(g)} serves, "
                 f"ready after {time.time() - t:.1f} s")

    def in_its_recovery(self):
        c = self.c
        k = self.r.choice([k for m in c.members for k in m])
        was = c.primary(c.group(k))
        c.stop(f"n{k}")
        pauses = [round(self.r.uniform(0, 0.25), 3) for _ in range(self.r.randint(1, 4))]
        for pause in pauses:
            named = not c.pair or c.record(c.group(k))[0] == k
            c.spawn(k, self.either(), *(["--standby", c.ports[k]["repl"]] if c.pair and not named and c.was_standby(k) else []))
            time.sleep(pause)
            c.stop(f"n{k}")
        c.bring_up(k, self.either)
        self.takeover(k, was)
        self.reached("faults")
        self.say(f"node {k} killed, and again {pauses} s after it started: ready")

    def breaks(self):
        kinds = [self.in_its_recovery]
        if self.c.pair:
            kinds.append(self.in_a_takeover)
        if len(self.c.members) > 1:
            kinds.append(self.in_a_move)
        self.r.choice(kinds)()

    def direction(self, to, broken):
        c = self.c
        todo = [("witness", i) for i in range(3)]
        for m in c.members:
            first = c.primary(c.group(m[0]))
            todo += [("node", k) for k in sorted(m, key=lambda k: k == first)]
        for kind, x in todo:
            (self.witness if kind == "witness" else self.change)(x, to)
            if len(c.members) > 1:
                self.move()
            if broken and kind == "node":
                self.breaks()
            c.check_clients()
        for name in c.procs:  # what was broken off went on with either engine
            if c.engine[name] != to:
                self.change(int(name[1:]), to)
        assert set(c.engine.values()) == {to}


def main():
    p = argparse.ArgumentParser()
    p.add_argument("a")
    p.add_argument("b")
    p.add_argument("--shape", choices=["cluster", "pair", "single"], default="cluster")
    p.add_argument("--rounds", type=int, default=2)
    p.add_argument("--seed", type=int, default=1)
    p.add_argument("--keep")
    o = p.parse_args()
    engines = {name: {x: os.path.join(os.path.abspath(d), f"snc_{x}") for x in ("server", "witness", "ctl")}
               for name, d in (("a", o.a), ("b", o.b))}
    work = o.keep or tempfile.mkdtemp(prefix="snc-change-")
    os.makedirs(work, exist_ok=True)
    c, rc = None, 1
    try:
        c = Cluster(work, engines, groups=2 if o.shape == "cluster" else 1, pair=o.shape != "single", seed=o.seed, engine="a")
        c.start_clients()
        run = Change(c, o.seed)
        for n in range(o.rounds):
            for to in ("b", "a"):
                run.direction(to, broken=n % 2 == 1)
            run.say(f"round {n + 1} of {o.rounds} is over")
        c.ready()
        c.end_clients()
        run.say(f"by hand: {c.single} times a node went on with its copy alone, {c.forced} times a decided promotion was forced, {c.held} times a held copy was cleared")
        need = {**run.need, "operations": 100 * o.rounds, "served": {"cluster": 1000, "pair": 300, "single": 50}[o.shape] * o.rounds}
        rc = check.check([f"{c.logs}/{f}" for f in sorted(os.listdir(c.logs))], need)
    except BaseException:
        traceback.print_exc()
    finally:
        if c:
            c.close()
        if rc == 0 and not o.keep:
            shutil.rmtree(work)
        else:
            print(f"logs in {work}")
    sys.exit(rc)


if __name__ == "__main__":
    main()
