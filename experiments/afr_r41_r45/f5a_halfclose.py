# AFR-R-43: a request followed by shutdown(SHUT_WR). Usage: f5a_halfclose.py N
import sys, time
from lib import *

n = int(sys.argv[1])
d = work_dir("f5a")
port, adm = free_ports(2)
srv = server(d, "n", port, adm)
try:
    cases = [("TOPOLOGY", frame(TOPOLOGY), 0, None),
             ("CREATE durable", frame(CREATE, ACCOUNT, account(b"hc-d")), 0, b"hc-d"),
             ("CREATE applied", frame(CREATE, ACCOUNT, account(b"hc-a"), flags=APPLIED), 0, b"hc-a"),
             ("CREATE durable, FIN after 200 ms", frame(CREATE, ACCOUNT, account(b"hc-w")), 0.2, b"hc-w")]
    for name, f, wait_s, key in cases:
        got = [half_close(port, f, wait_s) for _ in range(n)]
        answered = sum(g is not None for g in got)
        time.sleep(0.5)
        made = f", accounts created {index_count(port, key)}" if key else ""
        print(f"{name}: answered {answered} of {n}{made}")
    print("server alive:", srv.p.poll() is None and bool(admin(adm, "HEALTH")))
finally:
    srv.stop()
    shutil.rmtree(d, ignore_errors=True)
