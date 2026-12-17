"""TLS cost on the client path (docs/PORT_AUTHENTICATION_DESIGN.md 9).

  tls_cost.py BUILD OUT [--reps N] [--seconds S] [--flood] [--server-cpus 0,1]
              [--server-mask CPUS] [--bench-cpu 2] [--data-root DIR]
              [--openssl "OpenSSL 3.5.10"]

One snc_server (a shard per --server-cpus entry, durable WAL under
--data-root) per rep and mode, plain then TLS, alternating; net_bench
(--bench-cpu, closed loop, deposits) against it. Run the script itself under
taskset on CPUs of its own. --server-mask starts the server under taskset, so
its other threads (the TLS handshake thread among them) run on those CPUs less
the shards'. --flood adds a plain and a TLS rep with silent TCP and
ClientHello connections from 127.0.0.2-9 on the client ports, from before
net_bench starts until it exits (M4).

The verdict is section 9's limits: TLS vs plain, and TLS vs plain under the
same flood, each at least 0.90x throughput and at most 1.10x p99 (medians).
It is INCOMPLETE, never PASS, when the conditions cannot be shown: a dirty or
unknown tree, OUT not empty, a binary linking libssl dynamically or another
OpenSSL than --openssl, CPUs not distinct cores on one node, a thread off its
CPUs in any sample in net_bench's window, a flood not covering that window,
or floods of the two modes not matched (attempts/s within 25%, 1000/s or
more). Writes OUT/tls_cost.json and per-rep logs in OUT/logs; exits 3 on
INCOMPLETE."""
import argparse
import errno
import json
import os
import shutil
import socket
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

REPO = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")


def cpus(s):
    out = set()
    for part in s.split(","):
        lo, _, hi = part.partition("-")
        out.update(range(int(lo), int(hi or lo) + 1))
    return out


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


def flood(ports, stop, n):
    """Odd sources send a ClientHello and wait; even ones stay silent."""
    ch = hello()
    held = []

    def close(socks):
        for s in socks:
            try:
                s.getpeername()
                n["connected"] += 1
            except OSError:
                pass
            s.close()

    while not stop.is_set():
        for src in range(2, 10):
            for p in ports:
                s = socket.socket()
                s.bind((f"127.0.0.{src}", 0))
                s.setblocking(False)
                n["attempts"] += 1
                e = s.connect_ex(("127.0.0.1", p))
                if e not in (0, errno.EINPROGRESS):
                    n["errors"] += 1
                    s.close()
                    continue
                if src % 2:
                    try:
                        n["hellos"] += s.send(ch) == len(ch)
                    except OSError:
                        n["hello_errors"] += 1
                held.append(s)
        if len(held) > 800:
            close(held[:400])
            del held[:400]
        time.sleep(0.002)
    close(held)


def threads(pid):
    """[tid, name, allowed CPUs, current CPU, ticks] of each thread of pid."""
    out = []
    for t in os.listdir(f"/proc/{pid}/task"):
        try:
            with open(f"/proc/{pid}/task/{t}/status") as f:
                st = f.read()
            with open(f"/proc/{pid}/task/{t}/stat") as f:
                name, rest = f.read().rsplit(")", 1)
        except OSError:
            continue
        x = rest.split()
        out.append([int(t), name.split("(", 1)[1], st.split("Cpus_allowed_list:")[1].split()[0], int(x[36]),
                    int(x[11]) + int(x[12])])
    return out


def sample(procs, stop, out):
    while True:
        s = {"ns": time.monotonic_ns()}
        for k, pid in procs.items():
            try:
                s[k] = threads(pid)
            except OSError:
                pass
        out.append(s)
        if stop.wait(0.5):
            return


def placement(a, samples, tls, lo, hi):
    """Reasons the samples inside [lo, hi] show a thread off its CPUs."""
    shard = {c: [] for c in cpus(a.server_cpus)}
    spare = cpus(a.server_mask) - set(shard) if a.server_mask else None
    bad = set()
    inside = [s for s in samples if lo <= s["ns"] <= hi]
    if len(inside) < 3:
        bad.add(f"{len(inside)} placement samples in the window")
    tls_seen = False
    for s in inside:
        for tid, name, allowed, cur, _ in s.get("server", []):
            al = cpus(allowed)
            if name.startswith("iou-"):
                continue
            if len(al) == 1 and min(al) in shard:
                if cur not in al:
                    bad.add(f"shard thread {tid} on CPU {cur}")
                if tid not in shard[min(al)]:
                    shard[min(al)].append(tid)
            elif name == "snc-tls":
                tls_seen = True
                if spare is not None and (not al <= spare or cur not in spare):
                    bad.add(f"handshake thread {tid} allowed {allowed}, on CPU {cur}")
            elif a.server_mask and not al <= cpus(a.server_mask):
                bad.add(f"server thread {tid} {name} allowed {allowed}")
        for tid, name, allowed, cur, _ in s.get("bench", []):
            if not cpus(allowed) <= {int(a.bench_cpu)} | os.sched_getaffinity(0) or cur not in cpus(allowed):
                bad.add(f"net_bench thread {tid} allowed {allowed}, on CPU {cur}")
        if s.get("bench") and not any(cpus(t[2]) == {int(a.bench_cpu)} for t in s["bench"]):
            bad.add("no net_bench thread pinned to --bench-cpu")
    for c, tids in shard.items():
        if len(tids) != 1:
            bad.add(f"{len(tids)} threads pinned to shard CPU {c}")
    if tls and not tls_seen:
        bad.add("no snc-tls thread seen")
    return sorted(bad)


def topology(a):
    """Reasons the CPUs in use are not distinct cores of one NUMA node."""
    me = os.sched_getaffinity(0)
    srv = cpus(a.server_mask or a.server_cpus)
    used = srv | {int(a.bench_cpu)} | me
    bad = []
    if me & (srv | {int(a.bench_cpu)}) or int(a.bench_cpu) in srv or not cpus(a.server_cpus) <= srv:
        bad.append(f"runner {sorted(me)}, server {sorted(srv)}, bench {a.bench_cpu} overlap")
    rows = [r.split() for r in subprocess.run(["lscpu", "-e=CPU,NODE,SOCKET,CORE"], capture_output=True,
                                              text=True, check=True).stdout.splitlines()[1:]]
    where = {int(r[0]): (r[1], r[2], r[3]) for r in rows}
    if not used <= set(where):
        return bad + [f"CPUs {sorted(used - set(where))} not in lscpu"]
    if len({where[c][:2] for c in used}) != 1:
        bad.append("CPUs in use span NUMA nodes or sockets")
    if len({where[c] for c in used}) != len(used):
        bad.append("CPUs in use share a core (SMT siblings)")
    return bad


def preflight(a):
    bad = topology(a)
    head = subprocess.run(["git", "-C", REPO, "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
    dirty = subprocess.run(["git", "-C", REPO, "status", "--porcelain"], capture_output=True, text=True).stdout
    if not head or dirty:
        bad.append("worktree not clean: " + (dirty.strip() or "no HEAD"))
    if os.listdir(a.out):
        bad.append(f"{a.out} not empty")
    for b in ("snc_server", "net_bench"):
        ldd = subprocess.run(["ldd", f"{a.build}/{b}"], capture_output=True, text=True).stdout
        if "libssl" in ldd or "libcrypto" in ldd:
            bad.append(f"{b} links OpenSSL dynamically")
    v = subprocess.run([f"{a.build}/snc_server", "--versions"], capture_output=True, text=True).stdout
    if not v.startswith(a.openssl + " "):
        bad.append(f"snc_server links {v.strip()!r}")
    return {"head": head, "snc_server_versions": v.strip(), "cpus": sorted(os.sched_getaffinity(0))}, bad


def rep(a, work, ca, tls, flooded, log):
    build, seconds, shards = a.build, a.seconds, len(a.server_cpus.split(","))
    (port,) = lx.free_ports(1, span=shards)
    data = tempfile.mkdtemp(dir=a.data_root or work)
    t = pa.tls_args(f"{ca.dir}/node") if tls else []
    mask = ["taskset", "-c", a.server_mask] if a.server_mask else []
    slog = open(log + ".server.log", "w")
    srv = subprocess.Popen([*mask, f"{build}/snc_server", "--shards", str(shards), "--cpus", a.server_cpus,
                            "--objects", "200000", "--data-dir", data, "--port", str(port), *map(str, t)],
                           stdout=slog, stderr=subprocess.STDOUT)
    ports = [port + i for i in range(shards)]
    stop, done = threading.Event(), threading.Event()
    n = dict.fromkeys(("attempts", "errors", "hellos", "hello_errors", "connected"), 0)
    fl, samples, bad = [], [], []
    procs = {"server": srv.pid}
    sm = threading.Thread(target=sample, args=(procs, done, samples))
    try:
        lx.wait(lambda: all(p in lx.listening() for p in ports), "client ports")
        f0 = time.monotonic_ns()
        if flooded:
            fl = [threading.Thread(target=flood, args=(ports, stop, n)) for _ in range(2)]
            for f in fl:
                f.start()
        b = ["--tls-dir", f"{ca.dir}/app", "--cluster-name", "lab"] if tls else []
        with open(log + ".bench.log", "w") as blog:
            nb = subprocess.Popen([f"{build}/net_bench", "--port", str(port), "--threads", "1", "--cpus",
                                   a.bench_cpu, "--objects", "100000", "--seconds", str(seconds), "--depth", "12",
                                   "--reads", "0", *b], stdout=blog, stderr=subprocess.STDOUT)
            procs["bench"] = nb.pid
            sm.start()
            rc = nb.wait(timeout=seconds * 4 + 120)
        stop.set()
        for f in fl:
            f.join()
        f1 = time.monotonic_ns()
        out = open(log + ".bench.log").read()
        if rc != 0:
            raise RuntimeError(out)
        lo, hi = map(int, out.split("window: steady ns ")[1].split()[:2])
        r = {"tls": tls, "flood": flooded, "ops_s": float(out.split("ops/s ")[1].split()[0]),
             "p99_ns": float(out.split(" p99 ")[1].split()[0]), "window_ns": [lo, (lo + hi) // 2, hi],
             "flood_ns": [f0, f1] if flooded else None}
        if tls:
            for what, text in (("net_bench", out), ("snc_server", open(log + ".server.log").read())):
                if f"tls: {a.openssl} " not in text and f", {a.openssl} " not in text:
                    bad.append(f"{what} TLS line lacks {a.openssl}")
        if flooded:
            r["flood_counts"] = dict(n, attempts_s=n["attempts"] * 1e9 / (f1 - f0))
            if not (f0 < lo and hi < f1):
                bad.append("flood does not cover the window")
        bad += placement(a, samples, tls, lo, hi)
        r["incomplete"] = bad
        r["placement"] = samples
        return r
    finally:
        stop.set()
        done.set()
        for f in fl:
            f.join()
        if sm.is_alive():
            sm.join()
        srv.terminate()
        srv.wait()
        slog.close()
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
    ap.add_argument("--openssl", default="OpenSSL 3.5.10")
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    env, bad = preflight(a)
    os.makedirs(os.path.join(a.out, "logs"), exist_ok=True)
    print(json.dumps(env), *bad, sep="\n", flush=True)
    work = tempfile.mkdtemp(prefix="snc-tlscost-")
    runs, med, verdict = [], {}, {}
    try:
        if not bad:
            ca = pa.CA(work)
            ca.issue("member", "node")
            ca.issue("client", "app")
            modes = [(False, False), (True, False)] + ([(False, True), (True, True)] if a.flood else [])
            for i in range(a.reps):
                for tls, fl in modes:
                    k = ("tls" if tls else "plain") + ("+flood" if fl else "")
                    r = rep(a, work, ca, tls, fl, os.path.join(a.out, "logs", f"{i}-{k}"))
                    r["rep"], r["mode"] = i, k
                    runs.append(r)
                    bad += [f"rep {i} {k}: {x}" for x in r["incomplete"]]
                    print(json.dumps({x: y for x, y in r.items() if x != "placement"}), flush=True)
            for tls, fl in modes:
                k = ("tls" if tls else "plain") + ("+flood" if fl else "")
                sel = [r for r in runs if r["mode"] == k]
                med[k] = {}
                for m in ("ops_s", "p99_ns"):
                    xs = [r[m] for r in sel]
                    med[k].update({m: statistics.median(xs), m + "_min": min(xs), m + "_max": max(xs),
                                   m + "_cv": statistics.pstdev(xs) / statistics.mean(xs)})
                if fl:
                    med[k]["flood_attempts_s"] = statistics.median(r["flood_counts"]["attempts_s"] for r in sel)
            for k in med:
                base = "plain+flood" if k == "tls+flood" else "plain"
                if k != base:
                    med[k]["ops_ratio"] = med[k]["ops_s"] / med[base]["ops_s"]
                    med[k]["p99_ratio"] = med[k]["p99_ns"] / med[base]["p99_ns"]
            if a.flood:
                p, t = med["plain+flood"]["flood_attempts_s"], med["tls+flood"]["flood_attempts_s"]
                if min(p, t) < 1000 or not 0.75 <= t / p <= 1.25:
                    bad.append(f"floods not matched: plain {p:.0f}/s, TLS {t:.0f}/s")
            verdict = {k: "PASS" if med[k]["ops_ratio"] >= 0.90 and med[k]["p99_ratio"] <= 1.10 else "FAIL"
                       for k in ("tls", "tls+flood") if k in med}
            print(json.dumps(med, indent=1))
        if bad:
            verdict = {k: "INCOMPLETE" for k in ("tls", "tls+flood")[:2 if a.flood else 1]}
            print("INCOMPLETE:", *bad, sep="\n  ")
        print("VERDICT", json.dumps(verdict), flush=True)
        with open(os.path.join(a.out, "tls_cost.json"), "w") as f:
            json.dump({"env": env, "incomplete": bad, "runs": runs, "medians": med, "verdict": verdict,
                       "args": vars(a)}, f, indent=1)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    sys.exit(3 if bad else 0)


if __name__ == "__main__":
    main()
