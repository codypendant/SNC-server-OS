# Admin-port probes: verbs with odd args, KEEP protocol abuse, long lines, half-close.
import sys, socket, random, time; sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from snclib import *
rnd = random.Random(int(sys.argv[1]) if len(sys.argv) > 1 else 7)
srv = Server(shards=2, tag="adm", extra=["--debug-admin"])
A = srv.adm
VERBS = ["HEALTH", "GAUGES", "GAUGES 0", "GAUGES 1", "GAUGES 2", "GAUGES -1", "GAUGES 99999999999999999999", "GAUGES 0x1",
         "STATUS", "RESOURCES", "AUDIT", "AUDIT ../x", "AUDIT .x", "AUDIT " + "a" * 200, "PROMOTE", "MOVE ROLE", "MOVE INFO 5",
         "MOVE INFO 99999", "MOVE ", "MOVE", "KEEP 1", "KEEP 0", "K 1 HEALTH", "DEBUG STALL 5 1", "DEBUG STALL 0 1",
         "DEBUG ACCEPT-HOLD 0", "DEBUG CKPT-HOLD ?", "DEBUG CKPT-HOLD x", "DEBUG MOVE-STOP put 0 hold:1",
         "DEBUG MOVE-STOP zzz 0 hold:1", "", "\0\0\0", "HEALTH\r", "x" * 70000]
def one(line, read=True, close_wr=False):
    try:
        s = socket.create_connection(("127.0.0.1", A), 2); s.settimeout(2)
        s.sendall(line)
        if close_wr: s.shutdown(socket.SHUT_WR)
        out = b""
        if read:
            while True:
                c = s.recv(65536)
                if not c: break
                out += c
        s.close(); return out
    except OSError as e:
        return repr(e).encode()
for v in VERBS:
    print(repr(v[:40]), "->", one(v.encode() + b"\n")[:100])
# keep protocol abuse
cases = [b"KEEP 1\n", b"KEEP 1\nK 1 HEALTH\n", b"KEEP 1\nK 1 HEALTH\nK 2 HEALTH\n"]
for cs in cases:
    print(repr(cs), "->", one(cs)[:200])
def kept(seq_lines, pause=0.2):
    s = socket.create_connection(("127.0.0.1", A), 2); s.settimeout(2)
    s.sendall(b"KEEP 1\n"); print(" ", s.recv(100))
    res = []
    for l in seq_lines:
        try:
            s.sendall(l); time.sleep(pause)
            res.append(s.recv(4096))
        except OSError as e:
            res.append(repr(e).encode()); break
    s.close(); return res
print("kept ok", kept([b"K 1 HEALTH\n", b"K 2 STATUS\n", b"K 3 GAUGES 0\n"])) 
print("kept bad seq", kept([b"K x HEALTH\n", b"K 2 HEALTH\n"]))
print("kept huge seq", kept([b"K " + b"9" * 21 + b" HEALTH\n"]))
print("kept move", kept([b"K 1 MOVE ROLE\n", b"K 2 HEALTH\n"]))
print("kept split", kept([b"K", b" 1", b" HEA", b"LTH\n", b"K 2 STATUS\n"], 0.05))
# fuzz random bytes
for i in range(400):
    n = rnd.choice([1, 5, 50, 500, 20000])
    b = bytes(rnd.choice(b"KMOVE HEALTHSTATUS 0123456789\n\r\0\xff") for _ in range(n))
    one(b, read=rnd.random() < 0.5, close_wr=rnd.random() < 0.3)
# many half-open conns
ss = []
for i in range(300):
    try: ss.append(socket.create_connection(("127.0.0.1", A), 2))
    except OSError: break
for s in ss: s.send(b"HEA")
print("health during 300 half-open:", one(b"HEALTH\n")[:80])
for s in ss: s.close()
time.sleep(0.6)
print("alive", srv.alive(), "health", (srv.health() or "")[:150])
log = srv.text(); print("log:", [l for l in log.splitlines() if "abort" in l.lower() or "error" in l.lower()][:10])
srv.stop()
