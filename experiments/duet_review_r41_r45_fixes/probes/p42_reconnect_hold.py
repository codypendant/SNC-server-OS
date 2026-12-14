# Duet probe on the AFR-R-42 fix: does a primary whose link died reconnect
# while stray connects flood the standby's replication port?
# Usage: p42_reconnect.py THREADS   (run from experiments/afr_r41_r45 of main 1b9ab58)
import socket, sys, threading, time
from lib import *
threads = int(sys.argv[1])
d = work_dir("p42")
p_cli, s_cli, repl, p_adm, s_adm, lp = free_ports(6)
la, auth = authority(d, lp)
common = ["--space-uuid", "c4" * 16, "--leases", f"127.0.0.1:{lp}", "--lease-authority", auth]
sb = server(d, "s", s_cli, s_adm, ["--standby", repl, *common])
pargs = ["--replica-of", f"127.0.0.1:{repl}", *common]
pr = server(d, "p", p_cli, p_adm, pargs)
def live():
    return "live=1" in (admin(p_adm, "STATUS") or "")
stop = threading.Event(); count = [0]
def stray():
    while not stop.is_set():
        try:
            s_ = socket.create_connection(("127.0.0.1", repl), 1); count[0] += 1; time.sleep(0.5); s_.close()
        except OSError:
            pass
try:
    end = time.time() + 20
    while not live() and time.time() < end: time.sleep(0.1)
    print("linked before:", live())
    ths = [threading.Thread(target=stray) for _ in range(threads)]
    for t in ths: t.start()
    time.sleep(1)
    pr.p.kill(); pr.p.wait(); time.sleep(0.5)
    t0 = time.time()
    pr = server(d, "p", p_cli, p_adm, pargs)
    end = time.time() + 30
    while not live() and time.time() < end: time.sleep(0.05)
    t1 = time.time()
    ok = live()
    c0 = count[0]; time.sleep(1); rate = count[0] - c0
    print(f"flood threads {threads} (~{rate} connects/s): restarted primary linked again: {ok} after {t1 - t0:.2f} s (limit 30 s)")
    r = call(p_cli, frame(CREATE, ACCOUNT, account(b"r")), 5)
    print("sync create during the flood:", r["status"])
finally:
    stop.set()
    for p in (pr, sb, la): p.stop()
    shutil.rmtree(d, ignore_errors=True)
