# Duet probe on the AFR-R-41/43 fix: idle or never-reading connections vs
# the per-shard connection cap. Usage: p41_slots.py N MODE (idle|unread_halfclosed)
import socket, sys, time
from lib import *
n, mode = int(sys.argv[1]), sys.argv[2]
d = work_dir("p41")
cli, adm = free_ports(2)
s = server(d, "n", cli, adm, [])
held = []
try:
    for i in range(n):
        c = socket.create_connection(("127.0.0.1", cli), 2)
        if mode == "unread_halfclosed":
            c.sendall(frame(TOPOLOGY) * 2000); c.shutdown(socket.SHUT_WR)
        held.append(c)
    time.sleep(2)
    try:
        r = call(cli, frame(TOPOLOGY), 3)
        res = f"answered status {r['status']}"
    except Exception as e:
        res = f"{type(e).__name__}: {e}"
    print(f"{n} {mode} connections held on shard 0's port; a new client: {res}")
    time.sleep(int(os.environ.get("HOLD","10")))
    try:
        r = call(cli, frame(TOPOLOGY), 3); res = f"answered status {r['status']}"
    except Exception as e:
        res = f"{type(e).__name__}: {e}"
    print(f"  after the hold (HOLD env, default 10 s): a new client: {res}")
finally:
    for c in held: c.close()
    s.stop(); shutil.rmtree(d, ignore_errors=True)
