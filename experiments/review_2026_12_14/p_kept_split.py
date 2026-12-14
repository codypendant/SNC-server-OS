# A kept admin request split across TCP segments.
import sys, socket, time; sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from snclib import *
srv = Server(shards=1, tag="kspl")
def run(parts, pause):
    s = socket.create_connection(("127.0.0.1", srv.adm), 2); s.settimeout(1.5)
    s.sendall(b"KEEP 1\n"); s.recv(100)
    for p in parts:
        s.sendall(p); time.sleep(pause)
    try: r = s.recv(300)
    except socket.timeout: r = b"<timeout>"
    s.close(); return r[:60]
for parts in ([b"K 1 HEALTH\n"], [b"K", b" 1 HEALTH\n"], [b"K ", b"1 HEALTH\n"], [b"K 1", b" HEALTH\n"], [b"K 1 ", b"HEALTH\n"], [b"K 1 HEA", b"LTH\n"], [b"K 1 MO", b"VE ROLE\n"]):
    print(parts, run(parts, 0.1))
print("HEALTH kept_proto:", [x for x in srv.health().split() if "kept_proto" in x])
srv.stop()
