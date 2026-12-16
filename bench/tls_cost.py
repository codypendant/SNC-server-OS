"""TLS cost on the client path (docs/PORT_AUTHENTICATION_DESIGN.md 9).

  tls_cost.py BUILD OUT [--reps N] [--seconds S] [--flood]

One snc_server (2 shards on CPUs 0,1, durable WAL) per rep and mode, plain
then TLS, alternating; net_bench (CPU 2, closed loop, deposits) against
it; run the script itself on CPU 3 (taskset). --flood adds a plain and a TLS rep with silent TCP and ClientHello connections from
127.0.0.2-9 on both client ports, from 2 s into the run, once net_bench's
connections are up (M4: established clients under a handshake flood). Prints one line per
rep and the medians, and writes OUT/tls_cost.json."""
import argparse
import json
import os
import shutil
import ssl
import statistics
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "tests"))
import test_listen_exposure as lx  # noqa: E402
import test_port_auth as pa  # noqa: E402


def hello():
    c = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    c.check_hostname, c.verify_mode = False, ssl.CERT_NONE
    c.set_alpn_protocols(["snc-client/1"])
    i, o = ssl.MemoryBIO(), ssl.MemoryBIO()
    s = c.wrap_bio(i, o)
    try:
        s.do_handshake()
    except ssl.SSLWantReadError:
        pass
    return o.read()


def flood(ports, stop, count):
    import socket
    ch = hello()
    stop.wait(2)  # after net_bench is connected: new handshakes lose to the flood (section 18)
    held = []
    while not stop.is_set():
        for src in range(2, 10):
            for p in ports:
                s = socket.socket()
                s.bind((f"127.0.0.{src}", 0))
                s.setblocking(False)
                try:
                    s.connect(("127.0.0.1", p))
                except OSError:
                    pass
                if src % 2:
                    try:
                        s.send(ch)
                    except OSError:
                        pass
                held.append(s)
                count[0] += 1
        if len(held) > 800:
            for s in held[:400]:
                s.close()
            del held[:400]
        time.sleep(0.002)
    for s in held:
        s.close()


def rep(build, work, ca, tls, seconds, flooded):
    (port,) = lx.free_ports(1, span=2)
    data = tempfile.mkdtemp(dir=work)
    t = pa.tls_args(f"{ca.dir}/node") if tls else []
    srv = subprocess.Popen([f"{build}/snc_server", "--shards", "2", "--cpus", "0,1", "--objects", "200000",
                            "--data-dir", data, "--port", str(port), *map(str, t)],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    stop, count = threading.Event(), [0]
    fl = []
    try:
        lx.wait(lambda: port in lx.listening() and port + 1 in lx.listening(), "client ports")
        if flooded:
            fl = [threading.Thread(target=flood, args=([port, port + 1], stop, count)) for _ in range(2)]
            for f in fl:
                f.start()
        b = ["--tls-dir", f"{ca.dir}/app", "--cluster-name", "lab"] if tls else []
        r = subprocess.run([f"{build}/net_bench", "--port", str(port), "--threads", "1", "--cpus", "2",
                            "--objects", "100000", "--seconds", str(seconds), "--depth", "12", "--reads", "0", *b],
                           capture_output=True, text=True, timeout=seconds * 4 + 120)
        if r.returncode != 0:
            raise RuntimeError(r.stdout + r.stderr)
        ops = float(r.stdout.split("ops/s ")[1].split()[0])
        p99 = float(r.stdout.split(" p99 ")[1].split()[0])
        return {"tls": tls, "flood": flooded, "ops_s": ops, "p99_ns": p99, "flood_conns": count[0]}
    finally:
        stop.set()
        for f in fl:
            f.join()
        srv.terminate()
        srv.wait()
        shutil.rmtree(data, ignore_errors=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("build")
    ap.add_argument("out")
    ap.add_argument("--reps", type=int, default=5)
    ap.add_argument("--seconds", type=float, default=10)
    ap.add_argument("--flood", action="store_true")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    work = tempfile.mkdtemp(prefix="snc-tlscost-")
    try:
        ca = pa.CA(work)
        ca.issue("member", "node")
        ca.issue("client", "app")
        runs = []
        modes = [(False, False), (True, False)] + ([(False, True), (True, True)] if a.flood else [])
        for i in range(a.reps):
            for tls, fl in modes:
                r = rep(a.build, work, ca, tls, a.seconds, fl)
                r["rep"] = i
                runs.append(r)
                print(json.dumps(r), flush=True)
        med = {}
        for tls, fl in modes:
            k = ("tls" if tls else "plain") + ("+flood" if fl else "")
            sel = [r for r in runs if r["tls"] == tls and r["flood"] == fl]
            med[k] = {"ops_s": statistics.median(r["ops_s"] for r in sel),
                      "p99_ns": statistics.median(r["p99_ns"] for r in sel)}
        for k in med:
            base = "plain+flood" if k == "tls+flood" else "plain"
            if k != base:
                med[k]["ops_ratio"] = med[k]["ops_s"] / med[base]["ops_s"]
                med[k]["p99_ratio"] = med[k]["p99_ns"] / med[base]["p99_ns"]
        print(json.dumps(med, indent=1))
        with open(os.path.join(a.out, "tls_cost.json"), "w") as f:
            json.dump({"runs": runs, "medians": med, "args": vars(a)}, f, indent=1)
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
