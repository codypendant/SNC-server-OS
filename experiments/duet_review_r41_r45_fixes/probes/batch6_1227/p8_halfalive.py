"""P8: a shard thread that panics (triggered here by mutant M4: all shards mint from one lease, so two shards mint
the same ID) - does the server stop, as C++ would on a crash, or go on half alive?"""
import sys, os, shutil, socket, time
sys.path.insert(0, "/tmp/duet770/out/probes")
from wire import *
RS = sys.argv[1]
root = "/tmp/duet770/scr/p8"; shutil.rmtree(root, ignore_errors=True); os.makedirs(root)
w = Witness(f"{root}/w")
s = Server(RS, 2, w, None, extra=["--no-mint-local"])
for c in s.conns: c.settimeout(3)
ids = []
try:
    for i in range(20):
        for e in range(2):
            r = s.call(e, 2, 0, TYPE_ID, args=create_args(1)); ids.append((e, r["status"], r["id"], r["owner"]))
except Exception as ex:
    print("a create got no answer:", type(ex).__name__, "after", len(ids), "answers")
time.sleep(0.5)
print("process alive:", s.p.poll() is None)
print("threads:", sorted(open(f"/proc/{s.p.pid}/task/{t}/comm").read().strip() for t in os.listdir(f"/proc/{s.p.pid}/task")) if s.p.poll() is None else "-")
for port_shard in range(2):
    try:
        c = socket.create_connection(("127.0.0.1", s.port + port_shard), timeout=2); c.settimeout(3)
        s.conns[port_shard] = c
        r = s.call(port_shard, 4)  # TOPOLOGY
        print(f"port of shard {port_shard}: TOPOLOGY answered status {r['status']}")
        # an exec on an object of each shard through this port
        for oid in {x[3]: x[2] for x in ids if x[1] == 0}.items():
            try:
                r = s.call(port_shard, 1, 0, OP_GET_BALANCE, target=oid[1]); print(f"  exec on shard {oid[0]}'s object via shard {port_shard}: status {r['status']}")
            except Exception as ex:
                print(f"  exec on shard {oid[0]}'s object via shard {port_shard}: no answer ({type(ex).__name__})")
    except Exception as ex:
        print(f"port of shard {port_shard}: {type(ex).__name__} {ex}")
print("stderr tail:", s.output().strip().splitlines()[-3:])
s.stop(); w.stop()
