#!/usr/bin/env python3
"""B2 recovery (CRITERIA.md B2, recovery): SIGKILL of every process of the system at RATE after 120 s of load,
then the time to serve again and the time until everything settles, measured from the restart on the same data.

The load runs as in bench/b2.py (no probes or conservation check). Every process of the system is killed after
120 s of load (amendment A2): the kill aims at 130 s after the load's first operation (CREATE_S, the account creation time of
earlier runs, after the client starts), while the client keeps running; it ends on its own, so its ack log is
complete. The ack log then shows when the first operation was sent: a kill outside 120 to 140 s after it makes
the run invalid (exit 2).
Then the system restarts with its own recovery:
  serving   snc: a balance read answers; restate: an ingress call answers; outbox: a query on acct answers
  settled   snc: emits_now 0 on every shard in two GAUGES samples in a row; restate: no invocation pending;
            outbox: the outbox table is empty
and every account is judged against the ack log as at a mark taken at the kill (bench/durability/snc.py):
acknowledged before the kill must be there, in doubt within bounds, money conserved.
Prints one JSON line; exit 0 iff the system served, settled within 600 s and the judge passed.
Usage (env as bench/b2.py sets it, DLW_MNT=DIR/mnt): b2_recover.py SYSTEM DIR RATE CREATE_S
"""
import json
import os
import signal
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path[:0] = [os.path.join(ROOT, "bench"), os.path.join(ROOT, "bench", "durability")]
import b2  # noqa: E402
import snc  # noqa: E402

START, WINDOW, KILL_AT, LOADED = 10 ** 12, 150, b2.KILL_AT, b2.LOADED
SETTLE_S = float(os.environ.get("B2_SETTLE_S", 600)) if b2.TEST else 600
NEVER = b2.TEST and os.environ.get("B2_SETTLE_NEVER") == "1"
CLIENTS = {"resp_bench", "net_bench"}


def alive(pid):
    try:
        return open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split()[0] != "Z"
    except OSError:
        return False


def comm(pid):
    try:
        return open(f"/proc/{pid}/comm").read().strip()
    except OSError:
        return ""


def client_start_ns(load):
    """When the load client process appears under the wrapper."""
    while load.poll() is None:
        if any(comm(p) in CLIENTS for p in b2.descendants(load.pid)):
            return time.monotonic_ns()
        time.sleep(0.02)
    return None


def first_op_ns(acks):
    """The intended send time of the run's first operation (the clients write the ack log at exit)."""
    return min((int(line.split()[3]) for line in open(acks) if line[0] in "and"), default=None)


def created(d):
    return b2.num(r"^load: \d+ objects in ([\d.]+)s", open(f"{d}/load.txt").read(), float)


def restart(system, d):
    """(stop, serving, settled, read) for the system restarted on its data."""
    if system == "snc":
        import random
        plan = json.load(open(os.path.join(ROOT, "bench/pilot_plan.json")))
        import pilot
        port, admin = random.randrange(20000, 32000, 16), random.randrange(40000, 50000)
        objects = int(b2.OBJECTS) + 1024
        log = open(f"{d}/server.log", "a")
        proc = subprocess.Popen(pilot.server_args(plan, "A", f"{ROOT}/build", 8, port, objects, None,
                                                  os.path.join(os.environ["DLW_MNT"], "data"))
                                + ["--admin-port", str(admin)] + os.environ.get("SNC_SERVER_ARGS", "").split(),
                                stdout=log, stderr=log)
        import s6

        def serving():
            if proc.poll() is not None:
                raise RuntimeError(f"snc_server exited {proc.returncode}")
            try:
                snc.read_all(port, ["0" * 32])
                return True
            except (OSError, RuntimeError):
                return False
        quiet = []

        def settled():
            if NEVER:
                return False
            kv = s6.parse_kv(s6.ask(admin, "GAUGES") or "")
            now = [kv.get(f"s{i}.emits_now") for i in range(8)]
            quiet.append(all(v == "0" for v in now))
            return len(quiet) > 1 and quiet[-1] and quiet[-2]

        def stop():
            proc.terminate()
            proc.wait()
        return stop, serving, settled, lambda ids: snc.read_all(port, ids)
    if system == "restate":
        import restate
        procs = restate.server(os.path.join(ROOT, "bench/restate"))

        def serving():
            try:
                restate.wait_serving()
                return True
            except RuntimeError:
                return False
        return (lambda: restate.stop(procs), serving, lambda: not NEVER and restate.delivered(timeout=0)[0] == 0,
                restate.read_all)
    import pg
    proc, port = pg.server(b2.PGBIN)
    try:
        ws = pg.workers(b2.PGBIN, port)
    except BaseException:
        pg.stop(proc)
        raise

    def q(sql):
        return pg.psql(b2.PGBIN, port, "-At", "-c", sql).strip()

    def serving():
        try:
            q("SELECT 1 FROM acct LIMIT 1")
            return True
        except RuntimeError:
            return False
    return (lambda: pg.stop_all(proc, ws), serving, lambda: not NEVER and q("SELECT count(*) FROM outbox") == "0",
            lambda ids: pg.read_all(b2.PGBIN, port, ids))


def serving_or_dead(serving):
    try:
        return serving()
    except RuntimeError as e:
        print(json.dumps({"recovery": f"did not serve: {e}"}))
        sys.exit(1)


def main():
    system, d, rate, create_s = sys.argv[1], sys.argv[2], int(sys.argv[3]), float(sys.argv[4])
    cmd = b2.command(system, d, rate, WINDOW)
    for flag, n in (("--verify", 0), ("--probe-pct", 1), ("--probe-slo-us", 1), ("--probe-grace-us", 1),
                    ("--probe-accounts", 1)):
        i = cmd.index(flag)
        del cmd[i:i + 1 + n]
    with open(f"{d}/load.txt", "w") as out:
        load = subprocess.Popen(cmd, stdout=out, stderr=subprocess.STDOUT)
    spawn = client_start_ns(load)
    if spawn is None:
        print(json.dumps({"recovery": None, "why": "the load ended before its client started"}))
        return 2
    time.sleep(max(0.0, (spawn + (create_s + KILL_AT) * 1e9 - time.monotonic_ns()) / 1e9))
    victims = {p: comm(p) for p in b2.descendants(load.pid) if comm(p) not in CLIENTS}
    for p in victims:
        try:
            os.kill(p, signal.SIGKILL)
        except ProcessLookupError:
            pass
    kill_ns = time.monotonic_ns()
    time.sleep(1)
    survived = sorted(n for p, n in victims.items() if alive(p))
    load.wait()
    if survived:
        print(json.dumps({"recovery": None, "why": f"still running after SIGKILL: {survived}"}))
        return 2
    t0 = first_op_ns(f"{d}/acks") if os.path.exists(f"{d}/acks") else None
    exact = None if t0 is None else (kill_ns - t0) / 1e9
    loaded = None if t0 is None else round(exact, 1)
    if loaded is None or not LOADED[0] <= exact <= LOADED[1]:
        print(json.dumps({"recovery": None, "why": f"killed after {loaded} s of load, not {LOADED[0]} to {LOADED[1]}",
                          "loaded_s": loaded, "aim_create_s": create_s, "create_s": created(d)}))
        return 2
    t_restart = time.monotonic()
    try:
        stop, serving, settled, read = restart(system, d)
    except (SystemExit, Exception) as e:
        # restate.py and pg.py give up starting after 120 s and 300 s, before the 600 s bound: a harness limit.
        print(json.dumps({"recovery": None, "why": f"the harness's server start gave up: {e}", "loaded_s": loaded,
                          "after_s": round(time.monotonic() - t_restart, 1)}))
        return 2
    try:
        while not serving_or_dead(serving):
            if time.monotonic() - t_restart > SETTLE_S:
                print(json.dumps({"recovery": f"did not serve within {SETTLE_S:g} s", "loaded_s": loaded}))
                return 1
            time.sleep(0.05)
        t_serve = time.monotonic() - t_restart
        if t_serve > SETTLE_S:
            print(json.dumps({"recovery": f"did not serve within {SETTLE_S:g} s", "loaded_s": loaded,
                              "serve_s": round(t_serve, 3)}))
            return 1
        while not settled():
            if time.monotonic() - t_restart > SETTLE_S:
                print(json.dumps({"recovery": f"did not settle within {SETTLE_S:g} s", "loaded_s": loaded,
                                  "serve_s": round(t_serve, 3)}))
                return 1
            time.sleep(0.1)
        t_settle = time.monotonic() - t_restart
        if t_settle > SETTLE_S:
            print(json.dumps({"recovery": f"did not settle within {SETTLE_S:g} s", "loaded_s": loaded,
                              "serve_s": round(t_serve, 3), "settle_s": round(t_settle, 3)}))
            return 1
        acc, total, removed = snc.bounds(f"{d}/acks", kill_ns, kill_ns, START, kill_ns)
        print(json.dumps({"recovery": "settled", "rate": rate, "loaded_s": loaded, "create_s": created(d),
                          "killed": sorted(set(victims.values())),
                          "serve_s": round(t_serve, 3), "settle_s": round(t_settle, 3)}), flush=True)
        try:
            return snc.judge_marks(acc, total, removed, START, kill_ns, kill_ns, kill_ns, read)
        except Exception as e:
            print(json.dumps({"recovery": None, "why": f"judge could not read: {type(e).__name__}: {e}"}))
            return 2
    finally:
        try:
            stop()
        except (OSError, RuntimeError, SystemExit, subprocess.SubprocessError) as e:
            print(json.dumps({"stop": f"after the measurement: {e}"}))


if __name__ == "__main__":
    sys.exit(main())
