# Duet probe: PL-6 residual. Does a READY left on the witness by an earlier
# sync+witness run let it promote the standby of a later async pair that
# runs with --leases + --accept-acked-write-loss?
import os, re, sys, time, signal, tempfile, shutil
sys.path.insert(0, "/home/user/w490/tests")
sys.argv = [sys.argv[0], "/home/user/b490"]
import test_async_failover as t
from witness_state import authority_id
from ports import free_ports
B = t.BUILD
work = tempfile.mkdtemp(prefix="duet-pl6-")
p_cli, s_cli, repl, p_adm, s_adm, wit = free_ports(6)
common = ["--objects", "100000", "--shards", "2"]
W = [f"{B}/snc_witness", "--port", str(wit), "--primary", f"127.0.0.1:{p_adm}", "--standby", f"sb@127.0.0.1:{s_adm}",
     "--state", f"{work}/witness.state", "--failover-ms", "500", "--poll-ms", "50"]
w = t.Proc(W + ["--new-state", "1"]); procs = [w]
mode = sys.argv[1] if False else os.environ.get("MODE", "async")
try:
    common += ["--lease-authority", authority_id(B, wit)]
    def primary(extra):
        return t.Proc([f"{B}/snc_server", "--port", str(p_cli), "--data-dir", f"{work}/p", "--admin-port", str(p_adm),
                       "--replica-of", f"sb@127.0.0.1:{repl}", "--replica-timeout-ms", "500"] + extra + common)
    def standby(uuid):
        return t.Proc([f"{B}/snc_server", "--port", str(s_cli), "--data-dir", f"{work}/s", "--admin-port", str(s_adm),
                       "--standby", str(repl), "--leases", f"127.0.0.1:{wit}", "--space-uuid", uuid] + common)
    # Phase 1: the reference pair, sync with --witness, until READY is on record.
    P = primary(["--witness", f"127.0.0.1:{wit}"]); procs.append(P)
    assert t.wait_port(p_adm), P.text()
    uuid = re.search(r"uuid=(\w+)", t.ask(p_adm, "HEALTH") or "").group(1)
    S = standby(uuid); procs.append(S)
    assert P.wait_for(r"standby back in sync", 30), P.text()
    assert w.wait_for(r"READY after", 10), w.text()
    # Both die at once: READY stays on record, nobody to promote.
    S.signal(signal.SIGKILL); P.signal(signal.SIGKILL); S.p.wait(); P.p.wait()
    time.sleep(1.5)
    if os.environ.get("STEP") == "1":
        # Operator step under review: restart the witness on the same state
        # file without the pair's --primary/--standby.
        w.stop()
        w = t.Proc([x for i, x in enumerate(W) if not (x in ("--primary", "--standby") or (i > 0 and W[i-1] in ("--primary", "--standby")))])
        procs.append(w)
        assert t.wait_port(wit), w.text()
    if os.environ.get("STEP") in ("5a", "5b"):
        # PR 688: re-added under group 1 to READY, then leaving HA again.
        base = [x for i, x in enumerate(W) if not (x in ("--primary", "--standby") or (i > 0 and W[i-1] in ("--primary", "--standby")))]
        g1 = ["--group", f"1=127.0.0.1:{p_adm},sb@127.0.0.1:{s_adm}"]
        w.stop(); w = t.Proc(base + g1); procs.append(w); assert t.wait_port(wit), w.text()
        P = primary(["--witness", f"127.0.0.1:{wit}"]); procs.append(P)
        assert t.wait_port(p_adm), P.text()
        S = standby(uuid); procs.append(S)
        assert P.wait_for(r"standby back in sync", 30), P.text()
        assert w.wait_for(r"group 1 READY", 15), w.text()
        S.signal(signal.SIGKILL); P.signal(signal.SIGKILL); S.p.wait(); P.p.wait()
        time.sleep(1.0)
        w.stop()
        w = t.Proc(base + (g1 if os.environ["STEP"] == "5a" else [])); procs.append(w)
        assert t.wait_port(wit), w.text()
    if os.environ.get("STEP") == "4":
        # PR 681 SR-4: re-add the pair under a group the witness never used.
        w.stop()
        base = [x for i, x in enumerate(W) if not (x in ("--primary", "--standby") or (i > 0 and W[i-1] in ("--primary", "--standby")))]
        w = t.Proc(base + ["--group", f"1=127.0.0.1:{p_adm},sb@127.0.0.1:{s_adm}"])
        procs.append(w)
        assert t.wait_port(wit), w.text()
    if os.environ.get("STEP") == "3":
        # A node whose term moved past the witness record (operator PROMOTE).
        print("NOTREADY at term 1 reply:", t.ask(wit, f"NOTREADY {uuid} 1"))
        raise SystemExit(0)
    if os.environ.get("STEP") == "2":
        # O1 of PR 681, simulated: the accepted-loss primary's NOTREADY, sent
        # to its --leases member before the phase-2 start.
        print("O1 NOTREADY reply:", t.ask(wit, f"NOTREADY {uuid} 0"))
    n_w = len(w.lines)
    # Phase 2: same directories, same witness; async + --leases + the flag.
    extra = ["--leases", f"127.0.0.1:{wit}", "--accept-acked-write-loss"] + (["--async-replica"] if mode == "async" else [])
    P = primary(extra); procs.append(P)
    assert t.wait_port(p_adm), P.text()
    S = standby(uuid); procs.append(S)
    t_end = time.time() + 30
    while "live=2" not in (t.ask(p_adm, "STATUS") or "") and time.time() < t_end: time.sleep(0.05)
    ids_a, ids_b = f"{work}/ids.a", f"{work}/ids.b"
    e, out = t.bench_ids(p_cli, ids_a, 500); assert e == 0, out
    time.sleep(1.0)
    S.signal(signal.SIGSTOP); time.sleep(0.2)
    e, out = t.bench_ids(p_cli, ids_b, 500); assert e == 0, out
    time.sleep(1.0)
    P.signal(signal.SIGKILL); P.p.wait(); S.signal(signal.SIGCONT)
    promoted = w.wait_for(r"failover:", 8, since=n_w) is not None
    role = re.search(r"role=(\w)", t.ask(s_adm, "STATUS") or "")
    miss = None
    if promoted:
        time.sleep(1.0)
        ea, _ = t.bench_ids(s_cli, ids_a, 0)
        eb, outb = t.bench_ids(s_cli, ids_b, 0)
        miss = dict(set_a_errors=ea, set_b_errors=eb)
    print(f"STEP={os.environ.get('STEP','0')} MODE={mode} promoted={promoted} role={role[1] if role else '?'} set_B_check={miss}")
    for l in w.lines[n_w:]:
        if "group" in l or "failover" in l: print("  w:", l)
finally:
    for p in procs: p.stop()
    shutil.rmtree(work, ignore_errors=True)
