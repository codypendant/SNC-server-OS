import sys, os, time, shutil, signal, tempfile
sys.path.insert(0, "/tmp/qa36c/tests"); sys.path.insert(0, "/tmp/qa36c-work")
import test_async_failover as af, witness_state
from lib import *
BUILD = sys.argv[1]; mode = sys.argv[2]; shards = int(sys.argv[3]) if len(sys.argv) > 3 else 2
rto = sys.argv[4] if len(sys.argv) > 4 else "0"
work = tempfile.mkdtemp(prefix="snc-qa36c-sync-")
p_cli, s_cli, repl, p_adm, s_adm, leases = af.free_ports(6)
common = ["--space-uuid", "a1"*16, "--objects", "10000", "--shards", str(shards), "--leases", f"127.0.0.1:{leases}"]
procs = [af.Proc(witness_state.lease_authority(BUILD, leases, f"{work}/leases.state"))]
common += ["--lease-authority", witness_state.authority_id(BUILD, leases)]
sb = af.Proc([f"{BUILD}/snc_server", "--port", str(s_cli), "--data-dir", f"{work}/s", "--admin-port", str(s_adm), "--standby", str(repl), "--debug-admin"] + common)
procs.append(sb)
rid=[100]
def nr(): rid[0]+=1; return rid[0]
try:
    assert af.wait_port(s_adm), sb.text()
    prim = af.Proc([f"{BUILD}/snc_server", "--port", str(p_cli), "--data-dir", f"{work}/p", "--admin-port", str(p_adm),
                    "--replica-of", f"127.0.0.1:{repl}", "--replica-timeout-ms", rto, "--debug-admin"] + common)
    procs.append(prim)
    assert af.wait_port(p_adm) and af.wait_port(p_cli), prim.text()
    c0 = Conn(p_cli)
    def mk(e):
        r = c0.call(create_f(nr(), e)); assert r["status"]==0 and r["durable"], r; return r["id"]
    a = mk(b"k1@x"); k3 = [mk(b"k3@x") for _ in range(30)]; q = mk(b"q@x"); d = mk(b"k5@x")
    time.sleep(0.3)
    if mode == "failover":
        w = [Conn(p_cli + i % shards) for i in range(4)]
        for j in range(50):
            for i,c in enumerate(w):
                c.send(setemail_f(nr(), k3[(j*4+i)%30], b"k1b@x" if j%2 else b"k3@x"))
        w[0].send(delete_f(nr(), a)); w[1].send(create_f(nr(), b"k1@x"))
        for c in w:
            while True:
                r = c.recv(0.5)
                if r is None or r == "EOF": break
        prim.signal(signal.SIGKILL)
        print("promote:", af.ask(s_adm, "PROMOTE"))
        t0 = time.time()
        while time.time()-t0 < 20:
            try:
                nc = Conn(s_cli); r = nc.call(lookup_f(nr(), b"q@x"), 0.5)
                if r and r != "EOF" and r["status"] == 0: break
            except OSError: pass
            time.sleep(0.05)
        print(f"new primary serving after {time.time()-t0:.2f}s")
        for k in [b"k1@x", b"k1b@x", b"k3@x", b"k5@x"]:
            for sh_ in range(shards):
                nc = Conn(s_cli + sh_); t1=time.time(); r = nc.call(lookup_f(nr(), k), 10)
                print(f"  new primary shard {sh_} INDEX {k.decode()}: {'HUNG' if r is None else ('st%d/%d' % (r['status'], len(ids(r))))} in {time.time()-t1:.3f}s")
        print("standby log tail:\n" + "\n".join(sb.lines[-6:]))
        raise SystemExit
    if mode.startswith("stop"):
        sb.signal(signal.SIGSTOP)
    else:
        print("pause:", af.ask(p_adm, "DEBUG REPL-PAUSE 1"))
    time.sleep(0.2)
    w = [Conn(p_cli + i % shards) for i in range(4)]
    w[0].send(setemail_f(nr(), a, b"k1b@x"))
    w[1].send(delete_f(nr(), k3[7]))
    w[2].send(create_f(nr(), b"k4@x"))
    w[3].send(delete_f(nr(), d)); w[3].send(create_f(nr(), b"k5@x"))
    time.sleep(0.3)
    for i,c in enumerate(w):
        r = c.recv(0.1)
        if r: print(f"write {i} answered early status={r['status']} durable={r['durable']}")
    keys = [b"k1@x", b"k1b@x", b"k3@x", b"k4@x", b"k5@x", b"q@x"]
    conns = [Conn(p_cli + i % shards) for i in range(2*shards)]
    ans, rmap = {}, {}
    for k in keys:
        for ci,c in enumerate(conns):
            x = nr(); rmap[x]=(k,ci); ans[(k,ci)] = None; c.send(lookup_f(x, k, 3 if k==b"k3@x" and ci%2 else 4096))
    def drain(t):
        end=time.time()+t
        while time.time()<end and any(v is None for v in ans.values()):
            for c in conns:
                r=c.recv(0.01)
                if r=="EOF": continue
                if r: ans[rmap[r["rid"]]]=r
    drain(1.5)
    def show(tag):
        for k in keys:
            rs=[ans[(k,ci)] for ci in range(len(conns))]
            print(f"  {tag} {k.decode():6s}: " + " ".join("held" if r is None else f"st{r['status']}/{len(ids(r))}" for r in rs))
    show("while unacked")
    t0=time.time()
    if mode == "stop-cont":
        sb.signal(signal.SIGCONT); drain(10); show(f"after SIGCONT {time.time()-t0:.2f}s")
    elif mode == "stop-kill":
        sb.signal(signal.SIGKILL); drain(15); show(f"after standby SIGKILL {time.time()-t0:.2f}s")
        for i,c in enumerate(w):
            r=c.recv(0.5); print(f"   write {i}: {None if r is None else (r if r=='EOF' else (r['status'], r['durable']))}")
    elif mode == "promote":
        print("promote standby:", af.ask(s_adm, "PROMOTE"))
        time.sleep(3)
        drain(3); show("after promote (old primary, repl paused)")
        print("resume:", af.ask(p_adm, "DEBUG REPL-PAUSE 0"))
        drain(10); show("after resume on old primary")
        print("old primary STATUS:", af.ask(p_adm, "STATUS"))
        for i,c in enumerate(w):
            r=c.recv(0.5); print(f"   write {i}: {None if r is None else (r if r=='EOF' else (r['status'], r['durable']))}")
        nc = Conn(s_cli)
        for k in keys:
            r = nc.call(lookup_f(nr(), k)); print(f"  new primary INDEX {k.decode()}: st{r['status']}/{len(ids(r))}")
        print("old primary alive:", prim.p.poll() is None)
    print("primary log tail:\n" + "\n".join(prim.lines[-8:]))
finally:
    for p in procs:
        try: p.signal(signal.SIGCONT)
        except Exception: pass
        p.stop()
    shutil.rmtree(work, ignore_errors=True)
