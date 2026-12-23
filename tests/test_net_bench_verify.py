#!/usr/bin/env python3
"""net_bench's Track B checks (docs/DIRECTION_COMPARISON_PLAN.md 4.1), on a
snc_server in durable mode (2 shards) with its data in /dev/shm. That
survives a process restart, not power loss: physical-storage durability is
checked by the device-mapper replay tests (bench/durability).

  conserve   transfers, deposits and the settlement probe at 10^12 starting
             balances: --verify finds every account exact, no rejections,
             the probe sees every credit in time.
  rejected   balances of 0: transfers without funds are counted as rejected,
             not as errors, and --verify still holds (they never applied).
  mismatch   a wrong --start-balance on existing accounts: --verify fails
             and exits 1.
  late       the server stopped 500 ms mid-window: probes due in the stall
             miss, because each read must answer by intended send + SLO + g.
  flags      the probe needs --rate and an SLO.
  kill       (own server) SIGKILL mid-run: every acknowledged write is there
             after restart, once owed cross-shard credits arrive.
  stale      negative control: a copy of the data from before a second run
             is rejected against both runs' acks (exit 3 if nothing
             acknowledged is missing).
  acks       --ack-log, read back by bench/durability/snc.py check on the
             stopped server's data: a mark after the run holds; a mark at
             the start fails (the run's writes cannot be there yet), and so
             does a wrong start balance.
  own        the test's own server: ports held by another process fail its
             start and stop its witness; a restart after another process
             took its port starts on a new one.
  ports      snc.py's server start against ports another process holds
             (base, the admin port, base and base + 1): "did not start",
             never a server that is not its own.

Usage: test_net_bench_verify.py BUILD_DIR [scenario ...]
"""
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_async_failover as af  # noqa: E402
import witness_state  # noqa: E402
from ports import serving  # noqa: E402

BUILD = sys.argv[1] if len(sys.argv) > 1 else "build"
ONLY = sys.argv[2:]
BIG = str(10**12)
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


class Server:
    def __init__(self):
        # The probe's 100 ms grace is shorter than the fdatasync stalls of a CI VM's disk.
        self.work = tempfile.mkdtemp(prefix="snc-verify-", dir="/dev/shm")
        self.mnt = os.path.join(self.work, "mnt")
        self.proc = self.auth = None
        try:
            self.auth = witness_state.Authority(BUILD, self.work)
            self.start()
        except BaseException:
            self.close()
            raise

    def start(self):
        """On a fresh block each time: a port given back by stop() can be taken by another process."""
        self.port = af.free_ports(1, span=2)[0]
        self.proc = af.Proc([f"{BUILD}/snc_server", "--shards", "2", "--port", str(self.port), "--objects", "40000",
                             "--data-dir", os.path.join(self.mnt, "data")] + self.auth.args)
        assert serving(self.proc.p, [self.port, self.port + 1]), self.proc.text()

    def bench(self, extra, ok=True, during=None):
        cmd = [f"{BUILD}/net_bench", "--port", str(self.port), "--threads", "2"] + extra
        p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        t = threading.Thread(target=during, daemon=True) if during else None
        if t:
            t.start()
        out, _ = p.communicate(timeout=180)
        if t:
            t.join()
        assert (p.returncode == 0) == ok, (cmd, p.returncode, out)
        return out

    def close(self):
        if self.proc:
            self.proc.stop()
        if self.auth:
            self.auth.stop()
        shutil.rmtree(self.work, ignore_errors=True)


def probe(out):
    m = re.search(r"probe: .* probed (\d+)  misses (\d+)  miss_pct [\d.]+  skipped (\d+)  reads (\d+)", out)
    assert m, out
    return dict(zip(["probed", "misses", "skipped", "reads"], map(int, m.groups())))


def rejected(out):
    return int(re.search(r"\n  rejected (\d+) ", out)[1])


def scenario_conserve(s):
    out = s.bench(["--objects", "4000", "--rate", "4000", "--seconds", "3", "--transfer", "40", "--reads", "50",
                   "--xfer-local", "0", "--start-balance", BIG, "--probe-pct", "5", "--probe-slo-us", "1000000",
                   "--verify"])
    assert " 0 mismatches " in out and ": ok" in out, out
    assert rejected(out) == 0, out
    p = probe(out)
    assert p["probed"] > 100 and p["misses"] == 0 and p["skipped"] == 0 and p["reads"] >= p["probed"], out
    print(f"conserve: 5024 accounts exact, {p['probed']} probes, 0 misses")


def scenario_rejected(s):
    out = s.bench(["--objects", "2000", "--rate", "3000", "--seconds", "1", "--transfer", "60", "--reads", "0",
                   "--start-balance", "0", "--verify"])
    assert rejected(out) > 100 and re.search(r"errors 0 ", out), out
    assert " 0 mismatches " in out, out
    print(f"rejected: {rejected(out)} transfers without funds counted apart; verify holds")


def scenario_mismatch(s):
    ids = os.path.join(s.work, "ids")
    s.bench(["--objects", "1000", "--ids", ids, "--seconds", "0"])
    out = s.bench(["--objects", "1000", "--ids", ids, "--rate", "1000", "--seconds", "1", "--reads", "0",
                   "--start-balance", "7", "--verify"], ok=False)
    assert "FAILED" in out, out
    print("mismatch: a wrong expectation fails --verify")


def scenario_late(s):
    def stall():
        time.sleep(1.5)
        s.proc.signal(signal.SIGSTOP)
        time.sleep(0.5)
        s.proc.signal(signal.SIGCONT)
    out = s.bench(["--objects", "4000", "--rate", "4000", "--seconds", "3", "--transfer", "50", "--reads", "0",
                   "--xfer-local", "0", "--start-balance", BIG, "--probe-pct", "10", "--probe-slo-us", "20000",
                   "--verify"], during=stall)
    p = probe(out)
    # About 0.3 s of 3 s of probes fall in or near the stall: they miss.
    assert p["misses"] >= 0.05 * p["probed"] and p["misses"] < p["probed"], out
    assert " 0 mismatches " in out, out
    print(f"late: {p['misses']} of {p['probed']} probes missed across a 500 ms stall")


def scenario_flags(s):
    for bad in (["--probe-pct", "1"], ["--probe-pct", "1", "--rate", "100"], ["--probe-pct", "101"],
                ["--start-balance", "-1"]):
        p = subprocess.run([f"{BUILD}/net_bench", "--port", str(s.port)] + bad, capture_output=True, text=True)
        assert p.returncode == 2, (bad, p.returncode, p.stdout, p.stderr)
    print("flags: bad probe settings refused")


def scenario_acks(s):
    acks = os.path.join(s.work, "acks")
    s.bench(["--objects", "2000", "--rate", "3000", "--seconds", "2", "--transfer", "50", "--reads", "20",
             "--xfer-local", "0", "--start-balance", BIG, "--ack-log", acks])
    s.proc.stop()
    kinds = [line[0] for line in open(acks)]
    assert kinds.count("c") == 2000 and kinds.count("a") > 3000 and set(kinds) <= {"c", "a"}, set(kinds)
    rc, out = snc_check(s, s.mnt, acks, 1 << 62, 1 << 62)
    assert rc == 0 and '"bad": 0' in out, out
    for t0, t1, start in ((1, 1, BIG), (1 << 62, 1 << 62, str(10**12 + 1))):
        rc, out = snc_check(s, s.mnt, acks, t0, t1, start)
        assert rc == 1, out
    print("acks: the ack log reads back exact after the run; early marks and wrong starts fail")


def scenario_own(_):
    real = af.free_ports
    held = [socket.create_server(("127.0.0.1", p)) for b in real(1, span=16) for p in (b, b + 1)]
    af.free_ports = lambda n, span=1: [held[0].getsockname()[1]]
    made, authority = [], witness_state.Authority
    witness_state.Authority = lambda *a: made.append(authority(*a)) or made[-1]
    try:
        Server()
        raise AssertionError("started with both shard ports held by another process")
    except AssertionError as e:
        assert "Address already in use" in str(e), e
    finally:
        af.free_ports, witness_state.Authority = real, authority
    assert made[0].proc.poll() is not None, "its witness still runs"
    s = Server()
    try:
        s.proc.stop()
        old = socket.create_server(("127.0.0.1", s.port))
        s.start()
        assert s.port != old.getsockname()[1]
        old.close()
    finally:
        s.close()
    for x in held:
        x.close()
    print("own: held ports fail the start and stop its witness; a restart moves off a taken port")


def scenario_ports(s):
    sys.path.insert(0, os.path.join(ROOT, "bench/durability"))
    import snc
    base = af.free_ports(1, span=16)[0]
    os.environ.update(DLW_MNT=os.path.join(s.work, "ports", "mnt"), SNC_SERVER_ARGS=" ".join(s.auth.args))
    os.makedirs(os.environ["DLW_MNT"])
    snc.free_ports = lambda n, span=1: [base]
    for held in ([base], [base + 15], [base, base + 1]):
        socks = [socket.create_server(("127.0.0.1", p)) for p in held]
        try:
            snc.server(BUILD, "2", "2000")
            raise AssertionError(f"started with {held} held by another process")
        except SystemExit as e:
            assert e.code == 2, e.code
        finally:
            for x in socks:
                x.close()
    proc, port = snc.server(BUILD, "2", "2000")
    assert {port, port + 1, port + 15} <= snc.listening(proc.pid)
    proc.terminate()
    proc.wait()
    print("ports: a held base, admin port or both shard ports: did not start; free ones: started")


def scenario_kill(_):
    """SIGKILL mid-run, the mark around it: cross-shard credits still owed at
    the kill are re-delivered after restart, and the check waits for them."""
    s = Server()
    try:
        kill_run(s)
    finally:
        s.close()


def kill_run(s):
    acks = os.path.join(s.work, "acks")
    mark = []

    def kill():
        time.sleep(1.5)
        mark.append(time.clock_gettime_ns(time.CLOCK_MONOTONIC))
        s.proc.signal(signal.SIGKILL)
        mark.append(time.clock_gettime_ns(time.CLOCK_MONOTONIC))
    s.bench(["--objects", "2000", "--rate", "3000", "--seconds", "4", "--transfer", "60", "--reads", "0",
             "--xfer-local", "0", "--start-balance", BIG, "--ack-log", acks, "--drain-s", "1"], ok=False, during=kill)
    s.proc.stop()
    rc, out = snc_check(s, s.mnt, acks, *mark)
    assert rc == 0 and '"bad": 0' in out, out
    print(f"kill: every write acknowledged before SIGKILL is there after restart ({out.strip()})")


def scenario_stale(_):
    """Negative control on a disposable image: a copy of the data taken
    between two runs lacks every update the second run acknowledged; the
    check must reject it, and accept the live data."""
    s = Server()
    try:
        ids, a1, a2 = (os.path.join(s.work, x) for x in ("ids", "a1", "a2"))
        common = ["--rate", "3000", "--seconds", "2", "--transfer", "50", "--reads", "0", "--xfer-local", "0",
                  "--start-balance", BIG]
        s.bench(["--objects", "2000", "--ids", ids, "--ack-log", a1] + common)
        s.proc.stop()
        stale = os.path.join(s.work, "stale")
        shutil.copytree(os.path.join(s.mnt, "data"), os.path.join(stale, "data"))
        cut = time.clock_gettime_ns(time.CLOCK_MONOTONIC)
        s.start()
        s.bench(["--objects", "2000", "--ids", ids, "--ack-log", a2] + common)
        s.proc.stop()
        acks = os.path.join(s.work, "acks")
        with open(acks, "w") as f:
            f.write(open(a1).read() + open(a2).read())
        rc, out = snc_check(s, s.mnt, acks, 1 << 62, 1 << 62)
        assert rc == 0, out
        rc, out = snc_check(s, stale, acks, 1 << 62, 1 << 62, image_end=cut)
        assert rc == 1 and '"removed": 0' not in out, out
        rc, out = snc_check(s, stale, a1, 1 << 62, 1 << 62, image_end=cut)
        assert rc == 3, out
        print(f"stale: the pre-run copy is rejected ({out.strip()[:60]}...), the live data accepted")
    finally:
        s.close()


def snc_check(s, work, acks, t0, t1, start=BIG, image_end=None):
    env = dict(os.environ, DLW_MNT=work, DLW_MARK_NS=str(t0), DLW_MARK_END_NS=str(t1),
               SNC_SERVER_ARGS=" ".join(s.auth.args))
    if image_end:
        env["DLW_IMAGE_END_NS"] = str(image_end)
    p = subprocess.run([sys.executable, os.path.join(ROOT, "bench/durability/snc.py"), "check", BUILD, acks, "2",
                        "40000", start], env=env, capture_output=True, text=True, timeout=180)
    return p.returncode, p.stdout + p.stderr


def main():
    scenarios = [("flags", scenario_flags), ("conserve", scenario_conserve), ("rejected", scenario_rejected),
                 ("mismatch", scenario_mismatch), ("late", scenario_late), ("kill", scenario_kill), ("stale", scenario_stale),
                 ("acks", scenario_acks), ("ports", scenario_ports),
                 ("own", scenario_own)]

    s = Server()
    try:
        for name, fn in scenarios:
            if not ONLY or name in ONLY:
                fn(s)
    finally:
        s.close()


if __name__ == "__main__":
    main()
