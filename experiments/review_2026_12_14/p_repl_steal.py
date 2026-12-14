# Any TCP connect to a standby's replication port replaces the primary's link.
import sys, socket, struct, time, subprocess, os, shutil; sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from snclib import *
TESTS = __import__("os").path.join(__import__("os").path.dirname(__import__("os").path.abspath(__file__)), "..", "..", "tests"); sys.path.insert(0, TESTS)
import witness_state
B = BUILD
work = f"/tmp/scratch-d-repl-{os.getpid()}"; os.makedirs(work)
p_cli, s_cli, repl, p_adm, s_adm, leases = (free_port() for _ in range(6))
common = ["--space-uuid", "b7" * 16, "--objects", "10000", "--shards", "1", "--leases", f"127.0.0.1:{leases}"]
procs = []
la = subprocess.Popen(witness_state.lease_authority(B, leases, f"{work}/leases.state"), stdout=open(f"{work}/la.log", "w"), stderr=subprocess.STDOUT); procs.append(la)
time.sleep(0.5)
common += ["--lease-authority", witness_state.authority_id(B, leases)]
sb = subprocess.Popen([f"{B}/snc_server", "--port", str(s_cli), "--data-dir", f"{work}/s", "--admin-port", str(s_adm), "--standby", str(repl)] + common, stdout=open(f"{work}/s.log", "w"), stderr=subprocess.STDOUT); procs.append(sb)
def wait_adm(p):
    t = time.time()
    while time.time() - t < 20:
        if admin(p, "HEALTH", 1): return True
        time.sleep(0.1)
    return False
try:
    assert wait_adm(s_adm), open(f"{work}/s.log").read()
    pr = subprocess.Popen([f"{B}/snc_server", "--port", str(p_cli), "--data-dir", f"{work}/p", "--admin-port", str(p_adm), "--replica-of", f"127.0.0.1:{repl}", "--replica-timeout-ms", "0"] + common, stdout=open(f"{work}/p.log", "w"), stderr=subprocess.STDOUT); procs.append(pr)
    assert wait_adm(p_adm), open(f"{work}/p.log").read()
    time.sleep(1)
    def timed_create():
        t = time.time()
        try:
            r = req(p_cli, hdr(CREATE, ACCOUNT, account_args(b"r")), timeout=5); st = r["status"]
        except Exception as e: st = repr(e)[:30]
        return st, round((time.time() - t) * 1000, 1)
    print("baseline create", [timed_create() for _ in range(3)])
    print("primary STATUS", admin(p_adm, "STATUS"))
    # stray connects to the standby's replication port, 20 per second, for 5 s
    stop = time.time() + 5; n = 0; res = []
    while time.time() < stop:
        try:
            s = socket.create_connection(("127.0.0.1", repl), 1); n += 1
            s.close()
        except OSError: pass
        if n % 10 == 0: res.append(timed_create())
        time.sleep(0.05)
    print("stray connects", n, "creates during:", res[:12])
    print("primary STATUS", admin(p_adm, "STATUS"))
    # one held connection (sends nothing)
    import threading
    go = [True]
    def hammer():
        while go[0]:
            try: socket.create_connection(("127.0.0.1", repl), 1).close()
            except OSError: pass
            time.sleep(0.002)
    th = threading.Thread(target=hammer); th.start()
    time.sleep(0.3)
    print("with a connect every ~2 ms:", [timed_create() for _ in range(4)])
    go[0] = False; th.join()
    s = socket.create_connection(("127.0.0.1", repl), 1)
    print("primary STATUS", admin(p_adm, "STATUS"))
    s.close(); time.sleep(1.5)
    print("after release:", [timed_create() for _ in range(2)])
    print("alive", sb.poll(), pr.poll())
finally:
    for p in procs:
        if p.poll() is None: p.kill(); p.wait()
    print("p.log tail:", open(f"{work}/p.log").read()[-1200:])
    shutil.rmtree(work, ignore_errors=True)
