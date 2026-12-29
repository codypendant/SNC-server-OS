#!/usr/bin/env python3
"""Directories the C++ build from before the repairs left when it was killed, started with the build that has them.

upgrade_cxx.py NEW_BUILD OLD_BUILD CASE...   start | grow | shrink | writes N | seed | lag
Each kill is a process kill (tests/cut.c, or SIGKILL under writes). What the new build refuses, one start and stop of the
old one must cure without a loss."""
import collections, os, random, re, shutil, signal, subprocess, sys, tempfile, threading, time
NEW, OLD, CASES = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), sys.argv[3:]
sys.argv = [sys.argv[0], NEW]
T = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../tests")
sys.path.insert(0, T)
import test_missing_log as m
import witness_state
from ports import free_ports

work = tempfile.mkdtemp(prefix="snc-upgrade-")
lib = f"{work}/cut.so"
subprocess.run(["cc", "-shared", "-fPIC", "-o", lib, f"{T}/cut.c", "-ldl"], check=True)
auth = witness_state.Authority(NEW, work)


def server(build, d, shards, *flags, **kw):
    m.BUILD = build
    return m.Server(d, auth.args, shards, *flags, **kw)


def judge(d, counts, ids, tally):
    """Every count on a copy: new build; if it refuses, old build once, then new build."""
    for n in counts:
        c = f"{d}={n}"
        m.copy(d, c)
        s = server(NEW, c, n)
        if s.up:
            lost = set(ids) - s.held(ids)
            tally[f"new {n}: " + ("LOST" if lost else "starts")] += 1
            s.end()
        else:
            why = re.sub(r"/\S+|\d+", "_", s.out.strip().splitlines()[-1])[:110]
            for k in dict.fromkeys([n, *counts]):
                o = server(OLD, c, k)
                if o.up:
                    o.end()
                    s = server(NEW, c, n)
                    cure = "old build cures it" if s.up and set(ids) <= s.held(ids) else "NOT CURED"
                    if s.up:
                        s.end()
                    break
            else:
                cure = "old build refuses too"
            tally[f"new {n}: refuses, {cure}: {why}"] += 1
        shutil.rmtree(c)


def cut(name, frm, to):
    base = f"{work}/{name}"
    s = server(OLD, base, frm)
    ids = s.create(24)
    s.end()
    before = m.checkpoint(base)  # nothing is written behind it, so the next start replaces the newest segments
    s = server(OLD, base, frm, "--checkpoint-s", "1")
    m.fc.wait(lambda: m.checkpoint(base) > before, "checkpoint")
    s.end()
    tally = collections.Counter()
    for k in range(1, 400):
        d = f"{base}-{k}"
        m.copy(base, d)
        s = server(OLD, d, to, env={"LD_PRELOAD": lib, "DATA": d, "CUT": str(k)})
        if s.up:
            s.end()
            shutil.rmtree(d)
            break
        judge(d, sorted({frm, to}), ids, tally)
        shutil.rmtree(d)
    print(f"{name}, {frm} to {to}, {k - 1} cuts:", *(f"  {v:4} {t}" for t, v in sorted(tally.items())), sep="\n", flush=True)


def writes(rounds):
    """SIGKILL at a random time under creates and deletes, a checkpoint every second, at the default group commit."""
    d, tally, ids = f"{work}/writes", collections.Counter(), []
    for _ in range(rounds):
        s = server(OLD, d, 2, "--checkpoint-s", "1")
        if not s.up:
            tally["old refuses its own directory"] += 1
            break
        def ask(got=ids, s=s):
            try:
                while True:
                    got += s.create(4)
                    s.delete(s.create(1)[0])
            except Exception:
                pass
        t = threading.Thread(target=ask)
        t.start()
        time.sleep(random.uniform(0.1, 2.4))
        s.end(signal.SIGKILL)
        t.join()
        judge(d, [2], ids, tally)
    print(f"writes, {rounds} kills, {len(ids)} accounts:", *(f"  {v:4} {t}" for t, v in sorted(tally.items())), sep="\n", flush=True)


def lag(rounds):
    """A standby the old build seeded from a primary under writes, promoted or not, killed before it got more log."""
    p, seeds, tally = f"{work}/lp", free_ports(1)[0], collections.Counter()
    acked = ["--accept-acked-write-loss"]
    P = server(OLD, p, 1, *acked, "--replica-of", f"127.0.0.1:{free_ports(1)[0]}", "--replica-timeout-ms", "300", "--seed-port",
               str(seeds), "--checkpoint-s", "0.2",
               "--ckpt-walk-batch", "1", "--ckpt-walk-min-us", "300", "--ckpt-walk-max-us", "300", "--ckpt-walk-ceiling-us", "300")
    assert P.up, P.out
    ids, stop = P.create(1500), threading.Event()
    def ask():
        while not stop.is_set():
            m.fc.deposit(P.base, random.choice(ids), 1)
    askers = [threading.Thread(target=ask) for _ in range(4)]
    for t in askers:
        t.start()
    standby = lambda: [*acked, "--standby", str(free_ports(1)[0]), "--replica-of", "127.0.0.1:1"]
    for k in range(rounds):
        time.sleep(0.3)
        s = f"{work}/ls{k}"
        S = server(OLD, s, 1, *standby(), "--seed-from", f"127.0.0.1:{seeds}")
        assert S.up, S.out
        what, role = "standby", standby
        if k % 2:
            assert m.fc.ask(S.admin, "PROMOTE") == "OK"
            what, role = "promoted", list
        S.end(signal.SIGKILL)

        def new():
            n = server(NEW, s, 1, *role())
            if n.up:
                assert what == "standby" or n.held(ids) == set(ids)
                n.end()
            return None if n.up else re.sub(r"/\S+|\d+", "_", n.out.strip().splitlines()[-1])[:60]

        why = new()
        cure = "starts"
        if why:
            before = m.checkpoint(s)
            O = server(OLD, s, 1, *role())
            assert O.up, O.out
            O.end()
            cure = "one start and stop of the old build cures it"
            if new():
                O = server(OLD, s, 1, *role(), "--checkpoint-s", "0.2")
                m.fc.wait(lambda: m.checkpoint(s) > before, "checkpoint")
                O.end()
                cure = "NOT CURED" if new() else "one checkpoint of the old build cures it"
        tally[f"{what}: {cure}" + (f": {why}" if why else "")] += 1
    stop.set()
    for t in askers:
        t.join()
    P.end()
    print(f"lag, {rounds} seeds:", *(f"  {v:4} {t}" for t, v in sorted(tally.items())), sep="\n", flush=True)


def seed():
    """A standby the old build killed while it was seeded, at every step; then the new build as its standby."""
    p, s, seeds = f"{work}/p", f"{work}/s", free_ports(1)[0]
    tally = collections.Counter()
    acked = ["--accept-acked-write-loss"]
    P = server(OLD, p, 1, *acked, "--replica-of", f"127.0.0.1:{free_ports(1)[0]}", "--replica-timeout-ms", "300", "--seed-port", str(seeds))
    assert P.up, P.out
    P.create(10)
    uuid = re.search(r"space uuid (\w+)", P.out)[1]
    standby = lambda: [*acked, "--standby", str(free_ports(1)[0]), "--replica-of", "127.0.0.1:1"]
    for k in range(1, 100):
        shutil.rmtree(s, ignore_errors=True)
        S = server(OLD, s, 1, *standby(), "--seed-from", f"127.0.0.1:{seeds}", env={"LD_PRELOAD": lib, "DATA": s, "CUT": str(k)})
        if S.up:
            S.end()
        elif S.p.returncode != 99:
            print(S.out)
            raise SystemExit("seed")
        try:
            named = m.checkpoint(s) > 0
        except (OSError, ValueError):
            named = False
        N = server(NEW, s, 1, *standby(), *([] if named else ["--space-uuid", uuid]))
        log = "log" if m.segments(s, 0) else "no log"
        tally[f"{'superblock' if named else 'no superblock'}, " + (f"starts, {log}" if N.up else "refuses: " + re.sub(r"/\S+|\d+", "_", N.out.strip().splitlines()[-1])[:190])] += 1
        if N.up:
            N.end()
        if S.up:
            break
    P.end()
    print(f"seed, {k - 1} cuts and one whole:", *(f"  {v:4} {t}" for t, v in sorted(tally.items())), sep="\n", flush=True)


try:
    for c in CASES:
        {"start": lambda: cut("start", 2, 2), "grow": lambda: cut("grow", 2, 4), "shrink": lambda: cut("shrink", 4, 2),
         "seed": seed, "lag": lambda: lag(12)}.get(c, lambda: writes(int(c)))()
finally:
    for p in m.Server.started:
        if p.poll() is None:
            p.kill()
            p.wait()
    auth.stop()
    shutil.rmtree(work, ignore_errors=True)
