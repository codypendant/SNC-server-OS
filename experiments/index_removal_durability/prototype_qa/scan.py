import sys, os, time, shutil, signal, tempfile
sys.path.insert(0, "/tmp/qa36c/tests"); sys.path.insert(0, "/tmp/qa36c-work")
import test_async_failover as af, witness_state
from lib import *
BUILD=sys.argv[1]; N=int(sys.argv[2]); extra=sys.argv[3:]
work = tempfile.mkdtemp(prefix="snc-qa36c-scan-")
p_cli, s_cli, repl, p_adm, s_adm, leases = af.free_ports(6)
common = ["--space-uuid", "a1"*16, "--objects", "60000", "--shards", "1", "--leases", f"127.0.0.1:{leases}"]
procs = [af.Proc(witness_state.lease_authority(BUILD, leases, f"{work}/leases.state"))]
common += ["--lease-authority", witness_state.authority_id(BUILD, leases)]
sb = af.Proc([f"{BUILD}/snc_server", "--port", str(s_cli), "--data-dir", f"{work}/s", "--admin-port", str(s_adm), "--standby", str(repl)] + common); procs.append(sb)
try:
    assert af.wait_port(s_adm)
    prim = af.Proc([f"{BUILD}/snc_server", "--port", str(p_cli), "--data-dir", f"{work}/p", "--admin-port", str(p_adm), "--replica-of", f"127.0.0.1:{repl}", "--replica-timeout-ms", "0"] + extra + common); procs.append(prim)
    assert af.wait_port(p_adm) and af.wait_port(p_cli), prim.text()
    c0 = Conn(p_cli); accs=[]
    for i in range(N):
        c0.send(create_f(i+1, f"u{i}@x".encode()))
    for i in range(N):
        accs.append(c0.recv(10)["id"])
    q = Conn(p_cli)
    def lat():
        t=time.time(); r=q.call(lookup_f(7, b"quiet@x"), 30); return (time.time()-t)*1e3, None if r is None else r["status"]
    print("quiet lookup before: %.2f ms st=%s" % lat())
    sb.signal(signal.SIGSTOP); time.sleep(0.2)
    w = Conn(p_cli)
    for i,a in enumerate(accs): w.send(setemail_f(1000+i, a, f"v{i}@x".encode()))
    time.sleep(2)
    refused=0
    while True:
        r = w.recv(0.2)
        if r is None: break
        refused += r["status"]!=0
    print(f"refused while held: {refused}/{N}")
    ls=[lat()[0] for _ in range(20)]
    print("quiet lookup with backlog: median %.2f ms max %.2f ms" % (sorted(ls)[10], max(ls)))
    print("RESOURCES:", af.ask(p_adm, "RESOURCES"))
finally:
    for p in procs:
        p.signal(signal.SIGCONT); p.stop()
    shutil.rmtree(work, ignore_errors=True)
