# AFR-R-42 follow-up (Duet's limit): the primary reaches the standby through a proxy that
# connects to the standby at once but delays the primary's bytes (so its Hello) by D ms,
# while strays from another address connect every 2 ms. Does the primary relink after a
# standby restart? (No netem in this container: no qdisc support in the kernel.)
# Strays stay open silently (HOLD_S seconds) so they occupy pending slots.
# Usage: r42_delayed_hello.py DELAY_MS ROUNDS [HOLD_S] [STRAY_SRC]
import socket, statistics, sys, threading, time
from lib import *

delay, rounds = int(sys.argv[1]) / 1000, int(sys.argv[2])
hold = float(sys.argv[3]) if len(sys.argv) > 3 else 0.0
BYTE = int(sys.argv[5]) if len(sys.argv) > 5 else 0
NSRC = int(sys.argv[4]) if len(sys.argv) > 4 else 8; src = f"127.0.0.2..{1 + NSRC}"
d = work_dir("r42dh")
p_cli, s_cli, repl, p_adm, s_adm, lp, px = free_ports(7)
la, auth = authority(d, lp)
common = ["--space-uuid", "c6" * 16, "--leases", f"127.0.0.1:{lp}", "--lease-authority", auth]


def pump(a, b, lag):
    try:
        while True:
            x = a.recv(65536)
            if not x:
                break
            if lag:
                time.sleep(lag)
            b.sendall(x)
    except OSError:
        pass
    for s in (a, b):
        try:
            s.shutdown(socket.SHUT_RDWR)
        except OSError:
            pass


def proxy():
    ls = socket.socket()
    ls.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    ls.bind(("127.0.0.1", px))
    ls.listen(16)
    while True:
        c, _ = ls.accept()
        try:
            u = socket.create_connection(("127.0.0.1", repl), 2)
        except OSError:
            c.close()
            continue
        for s in (c, u):
            s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        threading.Thread(target=pump, args=(c, u, delay), daemon=True).start()
        threading.Thread(target=pump, args=(u, c, 0), daemon=True).start()


def live():
    return "live=1" in (admin(p_adm, "STATUS") or "")


def wait_live(limit):
    t0 = time.time()
    while not live():
        if time.time() - t0 > limit:
            return None
        time.sleep(0.005)
    return time.time() - t0


def stray(stop):
    n, held = 0, []
    while not stop.is_set():
        while held and held[0][0] < time.time():
            held.pop(0)[1].close()
        try:
            s = socket.socket()
            s.bind((f"127.0.0.{2 + n % NSRC}", 0))
            s.settimeout(1)
            s.connect(("127.0.0.1", repl))
            if BYTE:
                s.sendall(b"S")
            if hold:
                held.append((time.time() + hold, s))
            else:
                s.close()
            n += 1
        except OSError:
            pass
        time.sleep(0.002)
    for _, s in held:
        s.close()
    stop.n = n


threading.Thread(target=proxy, daemon=True).start()
sb = server(d, "s", s_cli, s_adm, ["--standby", repl, *common])
pr = server(d, "p", p_cli, p_adm, ["--replica-of", f"127.0.0.1:{px}", "--replica-timeout-ms", "0", *common])
try:
    print(f"Hello delay {delay * 1000:g} ms, strays from {src} held {hold:g} s | linked in {wait_live(30)}")
    for flood in (False, True):
        res, connects = [], 0
        for r in range(rounds):
            stop = threading.Event()
            th = threading.Thread(target=stray, args=(stop,))
            if flood:
                th.start()
            sb.p.kill()
            sb.p.wait()
            while live():
                time.sleep(0.005)
            sb.start()
            res.append(wait_live(10))
            if flood:
                stop.set()
                th.join()
                connects += stop.n
            if res[-1] is None:
                wait_live(30)
        got = [x for x in res if x is not None]
        line = f"flood={flood} ({connects} stray connects): relinked within 10 s {len(got)}/{rounds}"
        if got:
            line += f", median {statistics.median(got):.3f} s, max {max(got):.3f} s"
        print(line)
finally:
    for p in (pr, sb, la):
        p.stop()
    shutil.rmtree(d, ignore_errors=True)
