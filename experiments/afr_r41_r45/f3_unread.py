# AFR-R-41: clients that send but never read. Usage: f3_unread.py CONNECTIONS SECONDS
import socket, sys, time
from lib import *

nc, secs = int(sys.argv[1]), float(sys.argv[2])
d = work_dir("f3")
port, adm = free_ports(2)
srv = server(d, "n", port, adm)
try:
    base = srv.rss_mb()
    burst = frame(TOPOLOGY) * 1365
    socks = []
    for _ in range(nc):
        s = socket.create_connection(("127.0.0.1", port), 5)
        s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4096)
        s.setblocking(False)
        socks.append(s)
    marks, t0 = [], time.time()
    while time.time() - t0 < secs:
        for s in socks:
            try:
                s.send(burst)
            except BlockingIOError:
                pass
        time.sleep(0.02)
        if not marks or time.time() - t0 >= len(marks) * secs / 3:
            marks.append(srv.rss_mb())
    rss = srv.rss_mb()
    print(f"connections {nc} seconds {secs:g}: rss start {base} MB, during {marks}, end {rss} MB, "
          f"per connection {(rss - base) / nc:.1f} MB")
    def cpu_s():
        f = open(f"/proc/{srv.p.pid}/stat").read().rsplit(")", 1)[1].split()
        return (int(f[11]) + int(f[12])) / os.sysconf("SC_CLK_TCK")
    c0 = cpu_s()
    time.sleep(3)
    print(f"server CPU over 3 s with those clients idle and unread: {cpu_s() - c0:.2f} s")
    t = time.time()
    ok = call(port, frame(TOPOLOGY), 5)["status"] == 0
    print(f"another client served: {ok} in {(time.time() - t) * 1000:.0f} ms")
    for s in socks:
        s.close()
    time.sleep(2)
    c0 = cpu_s()
    time.sleep(3)
    print(f"server CPU over 3 s after they closed: {cpu_s() - c0:.2f} s")
    print(f"rss 2 s after the clients closed: {srv.rss_mb()} MB")
finally:
    srv.stop()
    shutil.rmtree(d, ignore_errors=True)
