"""Duet probe for #357: can a NEW client connect to a TLS client port during a handshake flood?
  p357_new_client_flood.py BUILD MODE SECONDS   MODE = none | multi (127.0.0.2-9) | single (127.0.0.2 only)
Starts one TLS snc_server (2 shards, CPUs 0,1), then after 2 s runs the flood from bench/tls_cost.py
(with the chosen sources) and, from 127.0.0.1, back-to-back net_bench runs of 0.5 s (fresh TLS
connections each time, client cert). Prints attempts, successes and failure reasons."""
import os, sys, shutil, subprocess, tempfile, threading, time, collections
SRC = os.environ.get("SNC_SRC", "/home/user/wt357")
sys.path.insert(0, os.path.join(SRC, "bench")); sys.path.insert(0, os.path.join(SRC, "tests"))
import tls_cost as tc, test_listen_exposure as lx, test_port_auth as pa

def flood(ports, stop, srcs):
    import socket
    ch = tc.hello(); held = []
    while not stop.is_set():
        for src in srcs:
            for p in ports:
                s = socket.socket(); s.bind((f"127.0.0.{src}", 0)); s.setblocking(False)
                try: s.connect(("127.0.0.1", p))
                except OSError: pass
                if src % 2 or len(srcs) == 1:
                    try: s.send(ch)
                    except OSError: pass
                held.append(s)
        if len(held) > 800:
            for s in held[:400]: s.close()
            del held[:400]
        time.sleep(0.002)
    for s in held: s.close()

build, mode, secs = sys.argv[1], sys.argv[2], float(sys.argv[3])
work = tempfile.mkdtemp(prefix="p357-")
ca = pa.CA(work); ca.issue("member", "node"); ca.issue("client", "app")
(port,) = lx.free_ports(1, span=2)
data = tempfile.mkdtemp(dir=work)
srv = subprocess.Popen([f"{build}/snc_server", "--shards", "2", "--cpus", "0,1", "--objects", "200000",
                        "--data-dir", data, "--port", str(port), *([] if os.environ.get("PLAIN") else map(str, pa.tls_args(f"{ca.dir}/node")))],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
stop = threading.Event(); fl = []
try:
    lx.wait(lambda: port in lx.listening() and port + 1 in lx.listening(), "client ports")
    srcs = {"none": [], "multi": list(range(2, 10)), "single": [2]}.get(mode) or list(range(2, 2 + int(mode[1:])))  # nN = N sources
    if srcs:
        fl = [threading.Thread(target=flood, args=([port, port + 1], stop, srcs)) for _ in range(2)]
        for f in fl: f.start()
    time.sleep(2)
    n = ok = 0; why = collections.Counter(); t_end = time.time() + secs
    while time.time() < t_end:
        n += 1
        try:
            r = subprocess.run(["taskset", "-c", "2", f"{build}/net_bench", "--port", str(port), "--threads", "1",
                                "--objects", "1000", "--seconds", "0.5", "--depth", "1", "--reads", "0",
                                *([] if os.environ.get("PLAIN") else ["--tls-dir", f"{ca.dir}/app", "--cluster-name", "lab"])],
                               capture_output=True, text=True, timeout=20)
            if r.returncode == 0: ok += 1
            else:
                if not os.environ.get("SHOWN"): os.environ["SHOWN"]="1"; print("FIRST FAILURE:", (r.stdout+r.stderr)[-600:])
                why[(r.stdout + r.stderr).strip().splitlines()[-1][:120] if (r.stdout + r.stderr).strip() else f"rc {r.returncode}"] += 1
        except subprocess.TimeoutExpired:
            why["timeout 20 s"] += 1
    print(f"mode={mode} attempts={n} ok={ok}")
    for k, v in why.most_common(): print(f"  {v}x {k}")
finally:
    stop.set()
    for f in fl: f.join()
    srv.terminate(); srv.wait(); shutil.rmtree(work, ignore_errors=True)
