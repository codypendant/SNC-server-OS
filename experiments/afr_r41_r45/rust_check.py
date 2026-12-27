# The same three wire behaviours against the Rust server (rust/src/bin/snc_rs_server.rs).
import socket, time
from lib import *

RS = os.path.join(HERE, "..", "..", "rust", "target", "release", "snc_rs_server")
d = work_dir("rs")
(port,) = free_ports(1)
srv = Proc([RS, "--shards", "1", "--leases", "127.0.0.1:1", "--lease-authority", "1",
            "--data-dir", f"{d}/n", "--port", str(port)], f"{d}/n.log")
end = time.time() + 20
while time.time() < end:
    try:
        socket.create_connection(("127.0.0.1", port), 1).close()
        break
    except OSError:
        time.sleep(0.05)
try:
    got = [half_close(port, frame(CREATE, ACCOUNT, account(b"rs"))) for _ in range(20)]
    print(f"half-close CREATE: answered {sum(g is not None for g in got)} of 20, statuses {set(got)}")
    a = call(port, frame(CREATE, ACCOUNT, account(b"rs")))["id"]
    for n in (0, 8, 24):
        r = call(port, frame(EXEC, GET_BALANCE, b"\x01" * n, target=a, flags=SEQ))
        print(f"GET_BALANCE, sequenced flag, {n} body bytes: status {r['status']}")
    s = socket.create_connection(("127.0.0.1", port), 5)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4096)
    s.setblocking(False)
    base, t0, burst = srv.rss_mb(), time.time(), frame(TOPOLOGY) * 1365
    while time.time() - t0 < 6:
        try:
            s.send(burst)
        except BlockingIOError:
            pass
        time.sleep(0.02)
    print(f"one client that never reads, 6 s: rss {base} -> {srv.rss_mb()} MB")
    t = time.time()
    try:
        st = call(port, frame(EXEC, GET_BALANCE, target=a), 5)["status"]
    except OSError as e:
        st = type(e).__name__
    print(f"another client meanwhile: {st} after {(time.time() - t) * 1000:.0f} ms")
    s.close()
    time.sleep(0.5)
    t = time.time()
    st = call(port, frame(EXEC, GET_BALANCE, target=a), 5)["status"]
    print(f"after that client closed: {st} after {(time.time() - t) * 1000:.0f} ms")
finally:
    srv.stop()
    shutil.rmtree(d, ignore_errors=True)
