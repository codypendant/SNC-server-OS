# AFR-R-42: plain TCP connects to a standby's replication port, sending nothing.
# Usage: f4_stray_connect.py [REPLICA_TIMEOUT_MS] (omitted: the default, 2000)
import socket, statistics, sys, threading, time
from lib import *

tmo = ["--replica-timeout-ms", sys.argv[1]] if len(sys.argv) > 1 else []

d = work_dir("f4")
p_cli, s_cli, repl, p_adm, s_adm, lp = free_ports(6)
la, auth = authority(d, lp)
common = ["--space-uuid", "c4" * 16, "--leases", f"127.0.0.1:{lp}", "--lease-authority", auth]
sb = server(d, "s", s_cli, s_adm, ["--standby", repl, *common])
pr = server(d, "p", p_cli, p_adm, ["--replica-of", f"127.0.0.1:{repl}", *tmo, *common])


acked = []


def create():
    t = time.time()
    try:
        r = call(p_cli, frame(CREATE, ACCOUNT, account(b"r")), 5)
        st = r["status"]
        if st == 0:
            acked.append(r["id"])
    except OSError as e:
        st = type(e).__name__
    return st, (time.time() - t) * 1000


def summary(rs):
    ms = [m for _, m in rs]
    bad = [st for st, _ in rs if st != 0]
    return f"{len(rs)} creates, median {statistics.median(ms):.1f} ms, max {max(ms):.0f} ms, not OK {len(bad)} {bad[:3]}"


def status(port):
    st = admin(port, "STATUS") or ""
    return " ".join(w for w in st.split() if w.split("=")[0] in ("role", "live", "degraded", "blocked"))


def stray(gap_s, stop):
    n = 0
    while not stop.is_set():
        try:
            socket.create_connection(("127.0.0.1", repl), 1).close()
            n += 1
        except OSError:
            pass
        time.sleep(gap_s)
    stop.n = n


try:
    end = time.time() + 20
    while "live=1" not in (admin(p_adm, "STATUS") or "") and time.time() < end:
        time.sleep(0.1)
    print("replica timeout:", tmo[1] if tmo else "default", "| pair linked:", status(p_adm))
    print("baseline:", summary([create() for _ in range(20)]))
    for gap in (0.05, 0.002):
        stop = threading.Event()
        th = threading.Thread(target=stray, args=(gap, stop))
        th.start()
        rs, seen, t0 = [], set(), time.time()
        while time.time() - t0 < 6:
            rs.append(create())
            seen.add(status(p_adm))
        stop.set()
        th.join()
        print(f"6 s with one connect every {gap * 1000:g} ms ({stop.n} connects):", summary(rs))
        print("  primary STATUS seen:", sorted(seen))
        time.sleep(1.5)
    held = socket.create_connection(("127.0.0.1", repl), 1)
    rs = [create() for _ in range(5)]
    print("one silent connection held open:", summary(rs))
    held.close()
    print("after:", summary([create() for _ in range(10)]))
    print("both alive:", sb.p.poll() is None and pr.p.poll() is None)
    print("primary STATUS at end:", status(p_adm))
    pr.p.kill()
    pr.p.wait()
    sb.stop()
    sb = server(d, "s", s_cli, s_adm, common)
    missing = sum(balance(s_cli, i) is None for i in acked)
    print(f"primary killed, standby restarted as primary: acknowledged creates missing {missing} of {len(acked)}")
finally:
    for p in (pr, sb, la):
        p.stop()
    shutil.rmtree(d, ignore_errors=True)
