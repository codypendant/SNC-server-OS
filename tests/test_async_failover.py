#!/usr/bin/env python3
"""AFR-R-10 and AFR-R-11 start-up refusals (PL-6), with R08's history
(docs/EVIDENCE.md section 2): can a witness promote a standby that lacks
writes its primary acknowledged?

Real processes: a primary snc_server, its standby (--leases, as always),
and one snc_witness (--failover-ms 500, --poll-ms 50) watching both.

  - async with --witness, and --replica-of without --witness (a sync
    timeout other than 0) and without --accept-acked-write-loss: the
    primary refuses to start (exit 2) and never opens its client port.
  - The history, for a sync primary with --witness (the reference) and for
    async and sync primaries without --witness that accept the loss:
    1. accounts are created with the standby live (set A);
    2. the standby is stopped (SIGSTOP) and accounts are created on the
       primary (set B, every create answered OK);
    3. the primary is SIGKILLed and the standby resumed;
    4. the witness, watching the standby that would be promoted, must not
       promote it: nothing ever recorded READY for this pair.

Before PL-6 an async primary with --witness reported READY and the witness
promoted its standby without set B (observed 2026-11-04).

Usage: test_async_failover.py BUILD_DIR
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
from witness_state import authority_id  # noqa: E402
from ports import ASK_FROM, free_ports  # noqa: E402

BUILD = sys.argv[1] if len(sys.argv) > 1 else "build"


def wait_port(port, timeout=60):
    t0 = time.time()
    while time.time() - t0 < timeout:
        try:
            socket.create_connection(("127.0.0.1", port), 0.2).close()
            return True
        except OSError:
            time.sleep(0.05)
    return False


class Proc:
    def __init__(self, args):
        self.p = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        self.lines = []
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in self.p.stdout:
            self.lines.append(line.rstrip())

    def wait_for(self, pattern, timeout, since=0):
        t_end = time.time() + timeout
        while time.time() < t_end:
            for l in list(self.lines)[since:]:
                if re.search(pattern, l):
                    return l
            time.sleep(0.01)
        return None

    def text(self):
        return "\n".join(self.lines)

    def signal(self, sig):
        if self.p.poll() is None:
            self.p.send_signal(sig)

    def stop(self):
        self.signal(signal.SIGCONT)
        self.signal(signal.SIGKILL)
        try:
            self.p.wait(timeout=30)
        except subprocess.TimeoutExpired:
            pass


def ask(port, line, timeout=2):
    try:
        with socket.create_connection(("127.0.0.1", port), timeout, source_address=ASK_FROM) as s:
            s.settimeout(timeout)
            s.sendall((line + "\n").encode())
            return s.makefile().readline().strip()
    except OSError:
        return None


def bench_ids(port, ids, objects):
    """net_bench --ids: creates `objects` accounts and lists them in `ids`
    or, if `ids` exists, uses the accounts it lists (a missing one is an
    error). Returns (errors, output)."""
    out = subprocess.run(
        [f"{BUILD}/net_bench", "--port", str(port), "--threads", "1", "--objects", str(objects),
         "--seconds", "0.3", "--route", "owner", "--reads", "100", "--depth", "16", "--ids", ids],
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=120).stdout
    e = re.search(r"errors (\d+)", out)
    return (int(e[1]) if e else None), out


def run(async_replica, witness, accept, refused=False):
    work = tempfile.mkdtemp(prefix="snc-async-")
    p_cli, s_cli, repl, p_adm, s_adm, wit = free_ports(6)
    common = ["--objects", "100000", "--shards", "2"]
    # The witness first: both nodes name it as their lease authority, and the
    # primary takes its mint lease block from it as it starts.
    # The standby is named: started last (N1), under the TLS suite it would take the name the
    # witness expects at its admin port, not the one the primary dials at its replica port.
    w = Proc([f"{BUILD}/snc_witness", "--port", str(wit), "--primary", f"127.0.0.1:{p_adm}",
              "--standby", f"sb@127.0.0.1:{s_adm}", "--state", f"{work}/witness.state",
              "--failover-ms", "500", "--poll-ms", "50", "--new-state", "1"])
    procs = [w]
    try:
        common += ["--lease-authority", authority_id(BUILD, wit)]
        # The primary first: it founds the space; the standby joins with its UUID (N1).
        prim = Proc([f"{BUILD}/snc_server", "--port", str(p_cli), "--data-dir", f"{work}/p",
                     "--admin-port", str(p_adm), "--replica-of", f"sb@127.0.0.1:{repl}",
                     "--replica-timeout-ms", "500"] +
                    (["--witness", f"127.0.0.1:{wit}"] if witness else ["--leases", f"127.0.0.1:{wit}"]) +
                    (["--async-replica"] if async_replica else []) +
                    (["--accept-acked-write-loss"] if accept else []) + common)
        procs.append(prim)
        if refused:
            rc = prim.p.wait(timeout=30)
            assert rc == 2 and not wait_port(p_cli, 1), f"rc {rc}\n" + prim.text()
            return prim.text()
        assert wait_port(p_adm), "primary never opened its admin port\n" + prim.text()
        if accept:
            assert prim.wait_for(r"can lose acknowledged writes \(--accept-acked-write-loss\)", 5), prim.text()
        uuid = re.search(r"uuid=(\w+)", ask(p_adm, "HEALTH") or "").group(1)
        sb = Proc([f"{BUILD}/snc_server", "--port", str(s_cli), "--data-dir", f"{work}/s",
                   "--admin-port", str(s_adm), "--standby", str(repl), "--leases", f"127.0.0.1:{wit}",
                   "--space-uuid", uuid] + common)
        procs.append(sb)
        assert wait_port(s_adm), "standby never opened its admin port\n" + sb.text()
        assert w.wait_for(r"primary up", 10), "witness never saw the primary\n" + w.text()
        if witness:
            # Started first (N1), the primary may run alone under a startup grant until its standby links.
            assert prim.wait_for(r"standby back in sync", 30), "standby never in sync\n" + prim.text()
        else:
            t_end = time.time() + 30
            while "live=2" not in (ask(p_adm, "STATUS") or "") and time.time() < t_end:
                time.sleep(0.05)
            assert "live=2" in (ask(p_adm, "STATUS") or ""), "standby never linked\n" + prim.text()

        # 1. Set A, with the standby live; give it time to catch up.
        ids_a, ids_b = f"{work}/ids.a", f"{work}/ids.b"
        err, out = bench_ids(p_cli, ids_a, 500)
        assert err == 0, out
        time.sleep(1.0)

        # 2. Set B, with the standby stopped: async acknowledges at once; sync
        # waits past --replica-timeout-ms, then runs alone; with --witness
        # NOT READY is recorded and nothing is acknowledged.
        n = len(prim.lines)
        sb.signal(signal.SIGSTOP)
        time.sleep(0.2)
        if witness:
            b = subprocess.Popen([f"{BUILD}/net_bench", "--port", str(p_cli), "--threads", "1", "--objects", "500",
                                  "--seconds", "0.3", "--route", "owner", "--depth", "16", "--ids", ids_b],
                                 stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            assert prim.wait_for(r"witness: NOT READY recorded", 5, since=n), "NOT READY not recorded\n" + prim.text()
            time.sleep(2)
            assert b.poll() is None and not os.path.exists(ids_b), "set B acknowledged on one copy"
            b.kill()
            b.wait()
        else:
            err, out = bench_ids(p_cli, ids_b, 500)
            assert err == 0 and os.path.exists(ids_b), "set B not acknowledged\n" + out + prim.text()

        # 3. Kill the primary, resume the standby.
        prim.signal(signal.SIGKILL)
        prim.p.wait(timeout=30)
        sb.signal(signal.SIGCONT)

        # 4. Promoted?
        promoted = w.wait_for(r"failover:", 8) is not None
        role = re.search(r"role=(\w)", ask(s_adm, "STATUS") or "")
        return dict(promoted=promoted, role=role[1] if role else "?",
                    witness_log=[l for l in w.lines if "group" in l or "failover" in l or "DEGRADE" in l])
    finally:
        for p in procs:
            p.stop()
        shutil.rmtree(work, ignore_errors=True)


def main():
    out = run(async_replica=True, witness=True, accept=True, refused=True)
    assert "AFR-R-10" in out and "promote a standby" in out, out
    out = run(async_replica=False, witness=False, accept=False, refused=True)
    assert "or --accept-acked-write-loss" in out, out
    for name, a, wt, acc in (("sync, witness", False, True, False), ("async, no witness, accepted", True, False, True),
                             ("sync, no witness, accepted", False, False, True)):
        r = run(async_replica=a, witness=wt, accept=acc)
        print(f"{name}: promoted {r['promoted']}, standby role {r['role']}")
        for l in r["witness_log"]:
            print("  witness:", l)
        assert not r["promoted"] and r["role"] == "s", r
    print("test_async_failover: ok (unsafe pairs refused at start; no witness promotes a standby without READY)")


if __name__ == "__main__":
    main()
