#!/usr/bin/env python3
"""Gate 3 of docs/RUST_DEFAULT_PLAN.md: one engine for hours. Two pairs and three witnesses with TLS, under load: a slot
moves every minute, and a process is killed or frozen every second one. Pair 0 and witness 2 run from the start to the end.
In the middle every other process gets a new certificate. Then check.py judges the clients' logs, and what the processes
use in the last fifth of the time is compared with the second fifth.

  hours.py BUILD [--minutes N] [--minute SECONDS] [--seed N] [--keep DIR]

Exit: as check.py; 1 also if a process uses over 5 % more."""
import argparse
import os
import shutil
import signal
import sys
import tempfile
import time
import traceback

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check  # noqa: E402
from change import Change  # noqa: E402
from cluster import CERTS, Cluster, wait  # noqa: E402

STEADY = ["n1", "n2", "w2"]
USES = ["memory KiB", "threads", "files"]


def uses(pid):
    with open(f"/proc/{pid}/status") as f:
        s = dict(x.split(":", 1) for x in f.read().splitlines())
    return int(s["VmRSS"].split()[0]), int(s["Threads"]), len(os.listdir(f"/proc/{pid}/fd"))


def frozen(pid):
    def state(t):
        with open(f"/proc/{pid}/task/{t}/stat") as f:
            return f.read().rsplit(")", 1)[1].split()[0]
    return all(state(t) == "T" for t in os.listdir(f"/proc/{pid}/task"))


def disk(path):
    size = 0
    for d, _, files in os.walk(path):
        for f in files:
            try:
                size += os.stat(os.path.join(d, f)).st_blocks * 512
            except FileNotFoundError:
                pass
    return size


class Hours(Change):
    def __init__(self, c, seed, minutes, minute):
        super().__init__(c, seed)
        self.minutes, self.minute, self.seen, self.young, self.born = minutes, minute, {}, {}, {}

    def sample(self):
        """What each process uses: over the time for those that run on, at the age of one minute for the others."""
        t = (time.time() - self.t0) / self.minute
        for name, p in self.c.procs.items():
            pid, since = self.born.get(name, (0, 0))
            if pid != p.pid:
                self.born[name] = pid, since = p.pid, t
            if name in STEADY:
                self.seen.setdefault(name, []).append((t, uses(pid)))
            elif since and 1 <= t - since < 1.5:
                self.born[name] = pid, 0
                what = "witness" if name[0] == "w" else "primary" if self.c.serves(int(name[1:])) else "standby"
                self.young.setdefault(f"restarted {what}", []).append((t, uses(pid)))
        for k in self.c.ports:
            self.disk = max(self.disk, disk(f"{self.c.work}/n{k}"))

    def freeze(self, name):
        """For less than the witnesses wait, or for longer: then the other node takes over while this one doesn't know."""
        c, p = self.c, self.c.procs[name]
        k = int(name[1:])
        was = name[0] == "n" and c.primary(1)
        p.send_signal(signal.SIGSTOP)
        wait(lambda: frozen(p.pid), f"{name} frozen")
        # A witness that wakes up takes its own pause for the primaries' silence, and has every standby promoted (AFR-R-73).
        t = self.r.choice([0.4, 1.0, 2.5, 5.0]) if was else 0.4
        time.sleep(t)
        p.send_signal(signal.SIGCONT)
        time.sleep(1)
        if name[0] == "n":
            if p.poll() is not None or c.health(k).get("role") not in ("p", "s"):
                c.stop(name)
                c.bring_up(k, "a")
            c.ready(1)
            self.takeover(was, was)
        self.say(f"{name} frozen for {t} s" + (f": node {c.primary(1)} serves, {was} did" if was else ""))

    def fault(self):
        k = self.c.primary(1)
        name = self.r.choice([f"n{k}", f"n{k}", f"n{self.c.peer(k)}", "w0", "w1"])
        if self.r.random() < 0.5:
            self.freeze(name)
        elif name[0] == "w":
            self.witness(int(name[1:]), "a")
        else:
            self.change(int(name[1:]), "a")
        self.reached("faults")

    def renew(self):
        c = self.c
        for name in ("w0", "w1", "n3", "n4"):
            self.sh_renew(name if name[0] == "w" else f"node-{name[1:]}")
            (self.witness if name[0] == "w" else self.change)(int(name[1:]), "a")
        c.ready()
        self.say("new certificates for all that may restart")

    def sh_renew(self, name):
        path = f"{self.c.work}/ca/{name}/cert.pem"
        with open(path) as f:
            old = f.read()
        self.c.sh(CERTS, "issue", f"{self.c.work}/ca", "member", name, "--renew")
        with open(path) as f:
            assert f.read() != old

    def main(self):
        self.disk = 0
        for m in range(self.minutes):
            self.move()
            if m % 2:
                self.fault()
            if m == self.minutes // 2:
                self.renew()
            self.c.check_clients()
            assert all(self.c.procs[n].poll() is None and self.c.procs[n].pid == self.born.get(n, (self.c.procs[n].pid,))[0]
                       for n in STEADY), "one that was to run on did not"
            while (left := self.t0 + (m + 1) * self.minute - time.time()) > 0:
                self.sample()
                time.sleep(min(left, self.minute / 4))

    def compare(self):
        """Exit 1 if a process uses over 5 % more in the last fifth than in the second."""
        fifth, rc = self.minutes / 5, 0

        def mean(rows, a, b, i):
            x = [u[i] for t, u in rows if a <= t < b]
            return sum(x) / len(x) if x else None
        for name, rows in [*self.seen.items(), *self.young.items()]:
            # Few of the others reach that age, so their halves are compared.
            spans = [(fifth, 2 * fifth), (4 * fifth, 1e9)] if name in STEADY else [(0, 2.5 * fifth), (2.5 * fifth, 1e9)]
            for i, what in enumerate(USES):
                old, new = (mean(rows, *s, i) for s in spans)
                bad = old is None or new is None or new > old * 1.05 + (i > 0) * 0.5
                rc |= bad
                print(f"  {'MORE ' if bad else ''}{name}: {what} {old and round(old, 1)}, then {new and round(new, 1)}")
        print(f"  the largest data directory: {self.disk / 2**20:.0f} MiB")
        return rc


def main():
    p = argparse.ArgumentParser()
    p.add_argument("build")
    p.add_argument("--minutes", type=int, default=300)
    p.add_argument("--minute", type=float, default=60)
    p.add_argument("--seed", type=int, default=1)
    p.add_argument("--keep")
    o = p.parse_args()
    engines = {"a": {x: os.path.join(os.path.abspath(o.build), f"snc_{x}") for x in ("server", "witness", "ctl")}}
    work = o.keep or tempfile.mkdtemp(prefix="snc-hours-")
    os.makedirs(work, exist_ok=True)
    c, rc = None, 1
    try:
        c = Cluster(work, engines, seed=o.seed)
        c.start_clients(pause=0.05)
        run = Hours(c, o.seed, o.minutes, o.minute)
        run.main()
        more = run.compare()
        c.ready()
        c.end_clients()
        seconds = o.minutes * o.minute
        judged = check.check([f"{c.logs}/{f}" for f in sorted(os.listdir(c.logs))],
                         {**run.need, "operations": int(20 * seconds), "served": int(10 * seconds)})
        rc = judged or more
        print(f"gate 3: {'passed' if rc == 0 else 'NOT PASSED'}")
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
