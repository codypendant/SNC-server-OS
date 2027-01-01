#!/usr/bin/env python3
"""A single node on one snc_witness grows to a pair (docs/AFR_LEASE_BLOCKS_FIRST_START.md section 4, LB-3):

  t4   creates, a restart, creates; then both members restart with --witness (the same witness and
       --lease-authority), the witness with --primary and --standby. The standby catches up, the
       witness chooses READY, the primary is killed and the witness promotes the standby, which serves
       every object acknowledged before the growth and mints new IDs, all distinct (LB-T4)
  t4h  t4 with the witness on its own address, 127.0.0.2, and a one-entry --peers naming itself
  t4b  the same growth with --leases kept on both members: replication linked (STATUS), READY never
       seen, NOT READY learned before the kill and held by a live witness after it, no promotion (LB-T4b);
       t4b_dead: that check fails when the witness is stopped before the kill
  t4r  t4, then the old primary rejoins as the promoted node's standby, the witness chooses READY at
       term 1, the promoted node is killed and the witness promotes the old primary to term 2, which
       serves every object acknowledged on either side (4 written after READY at term 1, so through the
       live stream to the rejoined node) and mints new IDs, all distinct
  t4z  t4 with the witness on --host 0.0.0.0 and no --peers (it dials itself at 127.0.0.1); TLS mode only,
       plaintext refuses a host that is not loopback
  t4c  a lone witness with --host on one address other than 127.0.0.1 and no --peers would dial
       itself at 127.0.0.1 and never reach its own quorum: refused at start; with --peers naming itself
       at that address it answers (LB-T4c)

Usage: test_lease_growth.py BUILD_DIR [case ...]
"""
import os
import re
import shutil
import signal
import socket
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_async_failover as af  # noqa: E402
import test_fail_closed as fc  # noqa: E402
from witness_state import authority_id, first_start  # noqa: E402
from ports import ASK_FROM, free_ports  # noqa: E402

BUILD = sys.argv[1] if len(sys.argv) > 1 else "build"
ONLY = sys.argv[2:]


def ha(whost, wit):
    """The witness's learned ha/0 decision, (uuid, term, degraded, primary). A refused or silent witness, or a
    malformed reply, fails the test: it is no evidence. Before the first decision (STATE 0 -) it waits for one."""
    for _ in range(200):
        with socket.create_connection((whost, wit), 2, ASK_FROM) as c:
            c.settimeout(2)
            c.sendall(b"READ ha/0\n")
            f = c.makefile().readline().split()
        if f != ["STATE", "0", "-"]:
            break
        time.sleep(0.05)
    assert len(f) == 6 and f[0] == "STATE" and f[4] in "01" and f[5] in "01", f
    return f[2], int(f[3]), int(f[4]), int(f[5])


def linked(adm):
    """Replication seen from the primary (STATUS live=shards), not from the witness's READY path."""
    m = re.search(r"shards=(\d+) live=(\d+)", af.ask(adm, "STATUS") or "")
    return bool(m) and m[1] == m[2]


def grow(work, source, whost="127.0.0.1", stop_witness=False, second=False, bind=None):
    """source: "--witness" or "--leases", on both members after the growth; whost: the witness's
    address, on its own --host with a one-entry --peers when not 127.0.0.1; bind: the witness's --host
    without --peers. After a promotion the old primary rejoins, and a write is answered only then (two
    copies); second: a second failover follows, and its old primary rejoins too.
    Returns the evidence."""
    p_cli, s_cli, p_adm, s_adm, repl, wit, a_sb, a_seed, s_seed = free_ports(9)
    state = f"{work}/witness.state"
    witness = [f"{BUILD}/snc_witness", "--port", str(wit), "--state", state]
    if whost != "127.0.0.1":
        witness += ["--host", whost, "--id", "0", "--peers", f"{whost}:{wit}"]
    if bind:
        witness += ["--host", bind]
    at = f"{whost}:{wit}"
    procs = []

    def start(args):
        p = af.Proc([str(a) for a in args])
        procs.append(p)
        return p
    try:
        w = start(first_start(witness))
        ident = authority_id(BUILD, at)
        node = [f"{BUILD}/snc_server", "--shards", "2", "--objects", "10000", "--lease-authority", ident]
        if source == "--leases":
            node += ["--accept-acked-write-loss"]
        prim = node + ["--port", p_cli, "--admin-port", p_adm, "--data-dir", f"{work}/p"]
        a = start(prim + ["--leases", at])
        assert af.wait_port(p_cli), a.text()
        ids = [fc.create_here(p_cli) for _ in range(4)]
        uuid = re.search(r"uuid=(\w+)", af.ask(p_adm, "HEALTH") or "").group(1)
        a.stop()
        a = start(prim + ["--leases", at])
        assert af.wait_port(p_cli), a.text()
        ids += [fc.create_here(p_cli) for _ in range(4)]
        a.stop()
        w.stop()

        # The growth: the standby is named.
        w = start(witness + ["--primary", f"pa@127.0.0.1:{p_adm}", "--standby", f"sb@127.0.0.1:{s_adm}",
                             "--failover-ms", "500", "--poll-ms", "50"])
        assert authority_id(BUILD, at) == ident
        # Under witnesses the standby first: a restarted primary serves only
        # after its standby answers (AFR-R-56 S3, BP-4).
        back = ["--replica-of", f"pa@127.0.0.1:{a_sb}", "--seed-port", s_seed] if source == "--witness" else []

        def standby():
            b = start(node + ["--port", s_cli, "--admin-port", s_adm, "--data-dir", f"{work}/s", "--standby", repl,
                              "--space-uuid", uuid, source, at] + back)
            assert af.wait_port(s_adm), b.text()
            return b
        if source == "--witness":
            b = standby()
        a = start(prim + [source, at, "--replica-of", f"sb@127.0.0.1:{repl}", "--replica-timeout-ms", "500"])
        assert af.wait_port(p_adm), a.text()
        if source != "--witness":
            b = standby()
        synced = a.wait_for(r"standby back in sync", 30) is not None if source == "--witness" else None
        fc.wait(lambda: linked(p_adm), "standby linked")
        ev = {"uuid": uuid, "synced": synced, "linked": True, "ready_seen": False}
        t_end = time.time() + (30 if source == "--witness" else 10)
        while time.time() < t_end:
            ev["ready_seen"] |= ha(whost, wit)[2] == 0
            if source == "--witness" and ev["ready_seen"]:
                break
            time.sleep(0.05)
        def probe():
            if not stop_witness:
                return ha(whost, wit)
            try:
                return ha(whost, wit)
            except OSError as e:
                return f"no answer: {type(e).__name__}"

        if stop_witness:
            w.stop()
        ev["before"] = probe()
        a.signal(signal.SIGKILL)
        a.p.wait(timeout=30)
        ev["promoted"] = w.wait_for(r"failover:", 10 if source == "--witness" else 5) is not None
        if ev["promoted"]:
            fc.wait(lambda: re.search(r"role=[pn]", af.ask(s_adm, "HEALTH") or ""), "standby promoted")
        ev["witness_alive"] = w.p.poll() is None
        ev["after"] = probe()
        ev["role"] = re.search(r"role=(\w)", af.ask(s_adm, "HEALTH") or "role=?")[1]
        if ev["promoted"]:
            ev["survived"] = all(fc.balance(s_cli, i) == (fc.OK, 1000000) for i in ids)
            a = start(prim + [source, at, "--replica-of", f"sb@127.0.0.1:{repl}", "--replica-timeout-ms", "500",
                              "--seed-port", a_seed,
                              "--rejoin", f"{a_sb},sb@127.0.0.1:{s_adm},sb@127.0.0.1:{s_seed}"])
            ev["rejoined"] = (a.wait_for(r"rejoin: starting as its standby", 30) is not None and
                              a.wait_for(r"standby, listening", 60) is not None)
            fc.wait(lambda: ha(whost, wit)[1:] == (1, 0, 1), "READY at term 1")
            ids += [fc.create_here(s_cli) for _ in range(8 if second else 4)]
            ev["distinct"] = len(set(ids)) == len(ids)
        if second and ev["promoted"]:
            since = len(w.lines)
            b.signal(signal.SIGKILL)
            b.p.wait(timeout=30)
            ev["promoted2"] = w.wait_for(r"failover:", 10, since) is not None
            fc.wait(lambda: re.search(r"role=[pn]", af.ask(p_adm, "HEALTH") or ""), "old primary promoted")
            ev["after2"] = ha(whost, wit)
            ev["survived2"] = all(fc.balance(p_cli, i) == (fc.OK, 1000000) for i in ids)
            start(node + ["--port", s_cli, "--admin-port", s_adm, "--data-dir", f"{work}/s", source, at] + back +
                  ["--rejoin", f"{repl},pa@127.0.0.1:{p_adm},pa@127.0.0.1:{a_seed}"])
            fc.wait(lambda: ha(whost, wit)[1:] == (2, 0, 0), "READY at term 2")
            new = [fc.create_here(p_cli) for _ in range(4)]
            ev["distinct2"] = len(set(ids + new)) == len(ids) + len(new)
        return ev
    finally:
        for p in procs:
            p.stop()


def t4(work):
    ev = grow(work, "--witness")
    assert ev["synced"] and ev["ready_seen"] and ev["promoted"] and ev["role"] in "pn" and ev["survived"] \
        and ev["distinct"] and ev["after"][:2] == (ev["uuid"], 1), ev
    print("t4: one node on one witness grew to a pair with --witness: caught up, READY, promoted by the "
          "witness, 8 pre-growth objects served, new IDs distinct")


def t4h(work):
    ev = grow(work, "--witness", "127.0.0.2")
    assert ev["ready_seen"] and ev["promoted"] and ev["role"] in "pn" and ev["survived"] and ev["distinct"], ev
    print("t4h: the same growth with the witness on its own address (127.0.0.2, a one-entry --peers): promoted, "
          "pre-growth objects served, new IDs distinct")


def t4r(work):
    ev = grow(work, "--witness", second=True)
    assert ev["promoted"] and ev["survived"] and ev["distinct"] and ev["rejoined"] and ev["promoted2"], ev
    assert ev["after2"][:2] == (ev["uuid"], 2) and ev["after2"][3] == 0 and ev["survived2"] and ev["distinct2"], ev
    print("t4r: after t4 the old primary rejoined, READY at term 1, second failover promoted it to term 2: "
          "16 objects from both terms served, new IDs distinct")


def t4z(work):
    if not os.environ.get("SNC_TEST_TLS"):
        print("t4z: TLS mode only")
        return
    ev = grow(work, "--witness", bind="0.0.0.0")
    assert ev["ready_seen"] and ev["promoted"] and ev["role"] in "pn" and ev["survived"] and ev["distinct"], ev
    print("t4z: the same growth with a lone witness on 0.0.0.0, no --peers: promoted, pre-growth objects "
          "served, new IDs distinct")


def not_ready_held(ev):
    """LB-T4b: replication linked, READY never seen, NOT READY learned for this space's term-0 primary
    before the kill, the same decision from a live witness after it, no promotion, the standby still one."""
    held = (ev["uuid"], 0, 1, 0)
    assert ev["linked"] and not ev["ready_seen"] and ev["before"] == held, ev
    assert ev["witness_alive"] and ev["after"] == held and not ev["promoted"] and ev["role"] == "s", ev


def t4b(work):
    ev = grow(work, "--leases")
    not_ready_held(ev)
    print("t4b: the same growth with --leases kept: linked, never READY, NOT READY held by a live witness "
          "across the kill, not promoted")


def t4b_dead(work):
    """The check of t4b cannot pass on a witness stopped after setup."""
    ev = grow(work, "--leases", stop_witness=True)
    assert str(ev["before"]).startswith("no answer"), ev
    try:
        not_ready_held(ev)
    except AssertionError:
        print(f"t4b_dead: a witness stopped before the kill fails the check ({ev['before']})")
        return
    raise AssertionError("t4b's check passed with the witness stopped")


def t4c(work):
    (port,) = free_ports(1)
    lone = [f"{BUILD}/snc_witness", "--port", str(port), "--state", f"{work}/w.state", "--new-state", "1",
            "--host", "127.0.0.2"]
    p = af.Proc(lone)
    p.p.wait(timeout=30)
    assert p.p.returncode == 2 and p.wait_for("never reach its own quorum", 5), (p.p.returncode, p.text())
    assert not os.path.exists(f"{work}/w.state")
    p = af.Proc(lone + ["--id", "0", "--peers", f"127.0.0.2:{port}"])
    try:
        assert authority_id(BUILD, f"127.0.0.2:{port}"), p.text()
    finally:
        p.stop()
    print("t4c: a lone witness on 127.0.0.2 without --peers: refused, no state written; with --peers naming "
          "itself there: answers")


CASES = {"t4": t4, "t4h": t4h, "t4r": t4r, "t4z": t4z, "t4b": t4b, "t4b_dead": t4b_dead, "t4c": t4c}


def main():
    for name in ONLY or list(CASES):
        work = tempfile.mkdtemp(prefix=f"snc-growth-{name}-")
        try:
            CASES[name](work)
        finally:
            shutil.rmtree(work, ignore_errors=True)
    print("test_lease_growth: ok")


if __name__ == "__main__":
    main()
