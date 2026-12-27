import os, socket, sys, time
sys.argv = [sys.argv[0], sys.argv[1]] + sys.argv[2:]
BUILD, RS, WORK = sys.argv[1], sys.argv[2], sys.argv[3]
sys.argv = [sys.argv[0], BUILD, RS, WORK]
sys.path.insert(0, "/tmp/duet774/scripts"); sys.path.insert(0, "/tmp/duet774/w777/tests")
import probe_keep as pk
pk.WORK = WORK
for eng, b in (("cxx", f"{BUILD}/snc_server"), ("rs", RS)):
    p, admin = pk.start(b)
    try:
        for verb in (b"HEALTH", b"STATUS"):
            for mode in ("same-send", "sep-shutdown"):
                got = 0
                for i in range(30):
                    s, h = pk.kept(admin)
                    if mode == "same-send":
                        s.sendall(b"K 1 " + verb + b"\n"); s.shutdown(socket.SHUT_WR)
                    else:
                        s.sendall(b"K 1 " + verb + b"\n"); time.sleep(0.05); s.shutdown(socket.SHUT_WR)
                    got += pk.line(s).startswith(b"1 ")
                    s.close()
                print(eng, verb.decode(), mode, "answered", got, "of 30", flush=True)
    finally:
        p.kill(); p.wait()
pk.auth.stop()
