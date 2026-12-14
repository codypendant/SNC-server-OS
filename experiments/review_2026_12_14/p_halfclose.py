# Request + shutdown(SHUT_WR): is the answer still delivered?
import sys, socket, struct, time; sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from snclib import *
srv = Server(shards=1, tag="hc")
res = {"topology": 0, "create": 0, "create_lost": 0}
for i in range(20):
    for kind in ("topology", "create"):
        s = socket.create_connection(("127.0.0.1", srv.port), 3); s.settimeout(3)
        f = hdr(TOPOLOGY) if kind == "topology" else hdr(CREATE, ACCOUNT, account_args(b"hc"))
        s.sendall(f); s.shutdown(socket.SHUT_WR)
        try:
            r, _ = recv_resp(s); res[kind] += 1
        except Exception:
            if kind == "create": res["create_lost"] += 1
        s.close()
r = req(srv.port, hdr(INDEX, 1, struct.pack("<II", 4096, 0) + b"hc"))
print(res, "accounts actually created:", len(r["body"]) // 16)
srv.stop()
