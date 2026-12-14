# Clients that pipeline small TOPOLOGY requests and never read: server-side
# output buffering per connection, no connection cap.
import sys, struct, socket, time; sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from snclib import *
NC = int(sys.argv[1]) if len(sys.argv) > 1 else 40
srv = Server(shards=1, tag="mem")
try:
    base = srv.rss_kb(); print("rss start MB", base // 1024)
    frame = hdr(TOPOLOGY) * 1365  # 65520 bytes: one 64 KiB read worth
    socks = []
    for i in range(NC):
        s = socket.create_connection(("127.0.0.1", srv.port), 5)
        s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4096)
        s.setblocking(False)
        socks.append(s)
    t = time.time()
    while time.time() - t < 15:
        for s in socks:
            try: s.send(frame)
            except BlockingIOError: pass
        time.sleep(0.05)
    rss = srv.rss_kb(); print("conns", NC, "rss MB", rss // 1024, "per conn MB", (rss - base) / 1024 / NC)
    print("alive (other client served)", srv.alive())
    print("health", srv.health()[:200])
finally:
    srv.stop()
