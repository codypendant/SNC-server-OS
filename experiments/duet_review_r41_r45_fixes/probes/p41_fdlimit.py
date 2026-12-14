# Duet probe: server at its fd limit (ulimit -n set by caller). Idle conns past the limit; CPU and recovery.
import socket, sys, time, resource
from lib import *
n = int(sys.argv[1])
d = work_dir("pfd"); cli, adm = free_ports(2)
s = server(d, "n", cli, adm, [])
import subprocess; subprocess.run(["prlimit", "--pid", str(s.p.pid), "--nofile=256:256"], check=True)
def cpu():
    f = open(f"/proc/{s.p.pid}/stat").read().split(); return (int(f[13]) + int(f[14])) / 100
held = []
try:
    for i in range(n):
        try: held.append(socket.create_connection(("127.0.0.1", cli), 2))
        except OSError: pass
    time.sleep(1); c0 = cpu(); time.sleep(3)
    print(f"{n} idle connects, server CPU over 3 s while held: {cpu() - c0:.2f} s")
    try: r = call(cli, frame(TOPOLOGY), 3); print("new client while held:", r["status"])
    except Exception as e: print("new client while held:", type(e).__name__)
    for c in held: c.close()
    held = []; time.sleep(2); c0 = cpu(); time.sleep(3)
    print(f"after release, CPU over 3 s: {cpu() - c0:.2f} s")
    try: r = call(cli, frame(TOPOLOGY), 3); print("new client after release:", r["status"])
    except Exception as e: print("new client after release:", type(e).__name__)
finally:
    for c in held: c.close()
    s.stop(); shutil.rmtree(d, ignore_errors=True)
