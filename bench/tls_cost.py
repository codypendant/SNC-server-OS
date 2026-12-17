"""TLS cost on the client path (docs/PORT_AUTHENTICATION_DESIGN.md 9).

  tls_cost.py BUILD OUT [--reps N] [--seconds S] [--flood] [--server-cpus 0,1]
              [--server-mask CPUS] [--bench-cpu 2] [--data-root DIR]

One snc_server (a shard per --server-cpus entry, durable WAL under
--data-root) per rep and mode, plain then TLS, alternating; net_bench
(--bench-cpu, closed loop, deposits) against it; run the script itself on a
CPU of its own (taskset). --server-mask starts the server under taskset, so
its other threads (the TLS handshake thread among them) run on those CPUs
less the shards'. --flood adds a plain and a TLS rep with silent TCP and
ClientHello connections from 127.0.0.2-9 on the client ports, from 2 s into
the run, once net_bench's connections are up (M4). Prints one line per rep and
the medians, and writes OUT/tls_cost.json with the verdict of section 9's
limits: TLS vs plain, and TLS vs plain under the same flood, each at least
0.90x throughput and at most 1.10x p99 (medians)."""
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


def threads(pid):
    """Each server thread's name, allowed CPUs and CPU ticks."""
    out = []
    for t in sorted(os.listdir(f"/proc/{pid}/task")):
        try:
            with open(f"/proc/{pid}/task/{t}/status") as f:
                st = f.read()
            with open(f"/proc/{pid}/task/{t}/stat") as f:
                ticks = sum(map(int, f.read().rsplit(")", 1)[1].split()[11:13]))
        except OSError:
            continue
        out.append([st.split("Name:")[1].split()[0], st.split("Cpus_allowed_list:")[1].split()[0], ticks])
    return out


def rep(a, work, ca, tls, flooded):
    build, seconds, shards = a.build, a.seconds, len(a.server_cpus.split(","))
    (port,) = lx.free_ports(1, span=shards)
    data = tempfile.mkdtemp(dir=a.data_root or work)
    t = pa.tls_args(f"{ca.dir}/node") if tls else []
    mask = ["taskset", "-c", a.server_mask] if a.server_mask else []
    srv = subprocess.Popen([*mask, f"{build}/snc_server", "--shards", str(shards), "--cpus", a.server_cpus,
                            "--objects", "200000", "--data-dir", data, "--port", str(port), *map(str, t)],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    ports = [port + i for i in range(shards)]
    stop, count = threading.Event(), [0]
    fl, seen = [], []
    try:
        lx.wait(lambda: all(p in lx.listening() for p in ports), "client ports")
        if flooded:
            fl = [threading.Thread(target=flood, args=(ports, stop, count)) for _ in range(2)]
            for f in fl:
                f.start()
            snap = threading.Timer(seconds / 2 + 2, lambda: seen.extend(threads(srv.pid)))
            snap.start()
            fl.append(snap)
        b = ["--tls-dir", f"{ca.dir}/app", "--cluster-name", "lab"] if tls else []
        r = subprocess.run([f"{build}/net_bench", "--port", str(port), "--threads", "1", "--cpus", a.bench_cpu,
                            "--objects", "100000", "--seconds", str(seconds), "--depth", "12", "--reads", "0", *b],
                           capture_output=True, text=True, timeout=seconds * 4 + 120)
        if r.returncode != 0:
            raise RuntimeError(r.stdout + r.stderr)
        ops = float(r.stdout.split("ops/s ")[1].split()[0])
        p99 = float(r.stdout.split(" p99 ")[1].split()[0])
        return {"tls": tls, "flood": flooded, "ops_s": ops, "p99_ns": p99, "flood_conns": count[0], "threads": seen}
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
    ap.add_argument("--server-cpus", default="0,1")
    ap.add_argument("--server-mask")
    ap.add_argument("--bench-cpu", default="2")
    ap.add_argument("--data-root")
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
                r = rep(a, work, ca, tls, fl)
                r["rep"] = i
                runs.append(r)
                print(json.dumps(r), flush=True)
        med = {}
        for tls, fl in modes:
            k = ("tls" if tls else "plain") + ("+flood" if fl else "")
            sel = [r for r in runs if r["tls"] == tls and r["flood"] == fl]
            med[k] = {}
            for m in ("ops_s", "p99_ns"):
                xs = [r[m] for r in sel]
                med[k].update({m: statistics.median(xs), m + "_min": min(xs), m + "_max": max(xs),
                               m + "_cv": statistics.pstdev(xs) / statistics.mean(xs)})
        for k in med:
            base = "plain+flood" if k == "tls+flood" else "plain"
            if k != base:
                med[k]["ops_ratio"] = med[k]["ops_s"] / med[base]["ops_s"]
                med[k]["p99_ratio"] = med[k]["p99_ns"] / med[base]["p99_ns"]
        verdict = {k: "PASS" if med[k]["ops_ratio"] >= 0.90 and med[k]["p99_ratio"] <= 1.10 else "FAIL"
                   for k in ("tls", "tls+flood") if k in med}
        print(json.dumps(med, indent=1))
        print("VERDICT", json.dumps(verdict))
        with open(os.path.join(a.out, "tls_cost.json"), "w") as f:
            json.dump({"runs": runs, "medians": med, "verdict": verdict, "args": vars(a)}, f, indent=1)
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
