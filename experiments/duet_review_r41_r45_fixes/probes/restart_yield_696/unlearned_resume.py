# Duet probe (PR 696): a supported static pair (sync, timeout 0, --leases) re-added under a fresh witness group,
# primary restarted with its newest flush lost and the standby offline. BP-4 says: never serve.
import os, re, sys, time, signal, tempfile, shutil, struct
sys.path.insert(0, "/home/user/w490/tests")
sys.argv = [sys.argv[0], "/home/user/b490"]
import test_async_failover as t
import test_proven as tp
from witness_state import authority_id
from ports import free_ports
B = t.BUILD
work = tempfile.mkdtemp(prefix="duet-unl-")
p_cli, s_cli, repl, p_adm, s_adm, wit = free_ports(6)
common = ["--objects", "100000", "--shards", "2"]
W = [f"{B}/snc_witness", "--port", str(wit), "--state", f"{work}/witness.state", "--failover-ms", "500", "--poll-ms", "50"]
w = t.Proc(W + ["--new-state", "1"]); procs = [w]
try:
    common += ["--lease-authority", authority_id(B, wit)]
    def primary(extra):
        return t.Proc([f"{B}/snc_server", "--port", str(p_cli), "--data-dir", f"{work}/p", "--admin-port", str(p_adm),
                       "--replica-of", f"sb@127.0.0.1:{repl}", "--replica-timeout-ms", "0"] + extra + common)
    P = primary(["--leases", f"127.0.0.1:{wit}"]); procs.append(P)
    assert t.wait_port(p_adm), P.text()
    uuid = re.search(r"uuid=(\w+)", t.ask(p_adm, "HEALTH") or "").group(1)
    S = t.Proc([f"{B}/snc_server", "--port", str(s_cli), "--data-dir", f"{work}/s", "--admin-port", str(s_adm),
                "--standby", str(repl), "--leases", f"127.0.0.1:{wit}", "--space-uuid", uuid] + common); procs.append(S)
    t_end = time.time() + 30
    while "live=2" not in (t.ask(p_adm, "STATUS") or "") and time.time() < t_end: time.sleep(0.05)
    ids = f"{work}/ids"
    e, out = t.bench_ids(p_cli, ids, 300); assert e == 0, out
    time.sleep(0.5)
    S.signal(signal.SIGKILL); P.signal(signal.SIGKILL); S.p.wait(); P.p.wait()
    damage = os.environ.get("DAMAGE", "1") == "1"
    if damage:
        tp.zero_newest(f"{work}/p")
    # Re-add under a fresh group (the #688 step), standby left down.
    w.stop(); w = t.Proc(W + ["--group", f"7=127.0.0.1:{p_adm},sb@127.0.0.1:{s_adm}"]); procs.append(w)
    assert t.wait_port(wit), w.text()
    P = primary(["--witness", f"127.0.0.1:{wit}", "--resume-single-copy", "0"]); procs.append(P)
    rc = None
    try:
        rc = P.p.wait(timeout=15)
    except Exception:
        pass
    serving = t.wait_port(p_cli, 2)
    res = None
    if serving:
        e, out = t.bench_ids(p_cli, ids, 0)
        res = f"reads of acknowledged set: errors {e}"
    print(f"DAMAGE={int(damage)} exit={rc} serving={serving} {res}")
    print("\n".join(l for l in P.lines if "restart" in l or "single copy" in l or "unlearned" in l)[:600])
finally:
    for p in procs: p.stop()
    shutil.rmtree(work, ignore_errors=True)
