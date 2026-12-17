"""TLS cost on the client path (docs/PORT_AUTHENTICATION_DESIGN.md 9).

  tls_cost.py BUILD OUT --approved SHA [--reps N] [--seconds S] [--flood]
              [--server-cpus 0,1] [--server-mask CPUS] [--bench-cpu 2]
              [--data-root DIR] [--openssl "OpenSSL 3.5.10"] [--flood-rate 11600]

One snc_server (a shard per --server-cpus entry, durable WAL under
--data-root) per rep and mode, plain then TLS, alternating; net_bench
(--bench-cpu, closed loop, deposits) against it. Run the script itself under
taskset on CPUs of its own. --server-mask starts the server under taskset, so
its other threads (the TLS handshake thread among them) run on those CPUs less
the shards'. --flood adds a plain and a TLS rep with silent TCP and
ClientHello connections from 127.0.0.2-9 on the client ports, from two
threads at --flood-rate connections/s in all (half send a ClientHello) on a
fixed schedule, from before net_bench starts until it exits (M4).

The verdict is section 9's limits: TLS vs plain, and TLS vs plain under the
same flood, each at least 0.90x throughput and at most 1.10x p99 (medians).
It is INCOMPLETE, never PASS, when the conditions cannot be shown: HEAD not
--approved or the tree dirty, OUT not empty, a binary linking libssl
dynamically or another OpenSSL than --openssl, CPUs not distinct cores of one
node, any error in a rep, or, in any 0.5 s sample inside net_bench's measured
window, a process unread, a thread off its CPUs, or a flood worker dead or
idle, or a flood rep's in-window connects or whole ClientHellos per second
under 95% of the schedule; or floods of the two modes not matched (median
in-window connects/s and ClientHellos/s within 25%, 1000/s or more).
Connections established (seen at close) are recorded, not gated: how many
the server lets complete is its answer to the flood, not the flood. Writes OUT/tls_cost.json and per-rep logs in OUT/logs;
exits 3 on INCOMPLETE."""
import argparse
import errno
import json
import os
import resource
import shutil
import socket
import ssl
import statistics
import struct
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "tests"))
import test_listen_exposure as lx  # noqa: E402
import test_port_auth as pa  # noqa: E402

REPO = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
COUNTS = ("attempts", "errors", "hellos", "hello_errors", "connected")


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


def flood(ports, stop, n, rate=5800):
    """rate connections/s on a fixed schedule, whatever the server does: each
    batch of 16 (sources 127.0.0.2-9 x ports, cycled) is due at a set time,
    and a late worker catches up. Odd sources send a ClientHello and wait;
    even ones stay silent. Sockets close with a reset, so none sits in
    TIME_WAIT on the flood's ports (a closed-loop flood that closed with FIN
    slowed bind() about 300x once half the ports were in TIME_WAIT). Counts
    into n; an exception ends the worker and is kept in n["exception"]."""
    held = []
    rst = struct.pack("ii", 1, 0)
    order = [(src, p) for src in range(2, 10) for p in ports]

    def close(socks):
        for s in socks:
            try:
                s.getpeername()
                n["connected"] += 1
            except OSError:
                pass
            s.close()

    try:
        ch = hello()
        t0, i = time.monotonic(), 0
        while not stop.is_set():
            wait = t0 + i * 16 / rate - time.monotonic()
            if wait > 0:
                stop.wait(wait)
                continue
            for k in range(16):
                src, p = order[(i * 16 + k) % len(order)]
                s = socket.socket()
                s.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, rst)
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
            i += 1
            if len(held) > 800:
                close(held[:400])
                del held[:400]
    except Exception as e:  # noqa: BLE001
        n["exception"] = repr(e)
    finally:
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


def sample(procs, workers, stop, out, err):
    """Every 0.5 s: each process's threads, each flood worker's counts and
    liveness. A failure is kept in err."""
    try:
        while True:
            s = {"ns": time.monotonic_ns()}
            for k, pid in procs.items():
                try:
                    s[k] = threads(pid)
                except OSError:
                    pass
            s["flood"] = [dict(n, alive=t.is_alive()) for t, n in workers]
            out.append(s)
            if stop.wait(0.5):
                return
    except Exception as e:  # noqa: BLE001
        err.append(f"sampler: {e!r}")


def placement(a, samples, tls, lo, hi):
    """Reasons a sample inside [lo, hi] shows a process unread or a thread off
    its CPUs. A shard is the one thread pinned to a shard CPU, the same TID
    throughout; a TLS rep has one snc-tls thread in every sample."""
    shard_cpus = cpus(a.server_cpus)
    mask = cpus(a.server_mask) if a.server_mask else None
    spare = mask - shard_cpus if mask else None
    me = os.sched_getaffinity(0)
    bench = {int(a.bench_cpu)}
    bad, shards = set(), {}
    inside = [s for s in samples if lo <= s["ns"] <= hi]
    if len(inside) < 3:
        bad.add(f"{len(inside)} placement samples in the window")
    for s in inside:
        for k in ("server", "bench", "runner"):
            if not s.get(k):
                bad.add(f"{k} threads unread in a sample")
        pinned = {c: [] for c in shard_cpus}
        handshake = []
        for tid, name, allowed, cur, _ in s.get("server", []):
            al = cpus(allowed)
            if name.startswith("iou-"):
                continue
            if name == "snc-tls":
                handshake.append(tid)
                if spare is not None and (not al <= spare or cur not in spare):
                    bad.add(f"handshake thread {tid} allowed {allowed}, on CPU {cur}")
            elif len(al) == 1 and min(al) in shard_cpus:
                pinned[min(al)].append(tid)
                if cur not in al:
                    bad.add(f"shard thread {tid} on CPU {cur}")
            elif mask is not None and not al <= mask:
                bad.add(f"server thread {tid} {name} allowed {allowed}")
        for c, tids in pinned.items():
            if len(tids) != 1:
                bad.add(f"{len(tids)} threads pinned to shard CPU {c}")
            elif shards.setdefault(c, tids[0]) != tids[0]:
                bad.add(f"shard CPU {c} thread changed {shards[c]} -> {tids[0]}")
        if tls and len(handshake) != 1:
            bad.add(f"{len(handshake)} snc-tls threads in a sample")
        for tid, name, allowed, cur, _ in s.get("bench", []):
            if not cpus(allowed) <= bench | me or cur not in cpus(allowed):
                bad.add(f"net_bench thread {tid} allowed {allowed}, on CPU {cur}")
        if s.get("bench") and not any(cpus(t[2]) == bench and t[3] in bench for t in s["bench"]):
            bad.add("no net_bench thread on --bench-cpu")
        for tid, name, allowed, cur, _ in s.get("runner", []):
            if not cpus(allowed) <= me or cur not in me:
                bad.add(f"runner thread {tid} allowed {allowed}, on CPU {cur}")
    return sorted(bad)


def flood_window(samples, lo, hi, target):
    """Counts per second between the first and last samples inside [lo, hi],
    and reasons the flood workers were not alive and working all along."""
    inside = [s for s in samples if lo <= s["ns"] <= hi]
    if len(inside) < 3:
        return {}, ["too few samples to show the flood"]
    bad = set()
    for prev, cur in zip(inside, inside[1:]):
        if len(cur["flood"]) != 2:
            bad.add(f"{len(cur['flood'])} flood workers")
        for i, (p, c) in enumerate(zip(prev["flood"], cur["flood"])):
            if not c["alive"] or "exception" in c:
                bad.add(f"flood worker {i} dead: {c.get('exception', 'ended')}")
            elif c["attempts"] <= p["attempts"] or c["hellos"] <= p["hellos"]:
                bad.add(f"flood worker {i} sent no connects or ClientHellos for a sample interval")
    first, last = inside[0], inside[-1]
    dt = (last["ns"] - first["ns"]) / 1e9
    rate = {k + "_s": sum(b[k] - a[k] for a, b in zip(first["flood"], last["flood"])) / dt for k in COUNTS}
    for k, want in (("attempts_s", target), ("hellos_s", target / 2)):
        if rate[k] < 0.95 * want:
            bad.add(f"flood {k} {rate[k]:.0f} under 95% of {want:.0f}")
    return rate, sorted(bad)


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
    """Reasons the run cannot count. Raises the open-file limit first: two
    flood workers hold up to about 1,700 sockets."""
    soft, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
    if soft < 65536 and hard > soft:
        resource.setrlimit(resource.RLIMIT_NOFILE, (min(hard, 65536), hard))
    bad = topology(a)
    if resource.getrlimit(resource.RLIMIT_NOFILE)[0] < 4096:
        bad.append(f"open-file limit {resource.getrlimit(resource.RLIMIT_NOFILE)} below 4096")
    head = subprocess.run(["git", "-C", REPO, "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
    dirty = subprocess.run(["git", "-C", REPO, "status", "--porcelain"], capture_output=True, text=True).stdout
    if head != a.approved:
        bad.append(f"HEAD {head or 'unknown'} is not --approved {a.approved}")
    if dirty:
        bad.append("worktree not clean: " + dirty.strip())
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
    """One rep: a result with its INCOMPLETE reasons, or an exception. Every
    child is stopped and reaped, net_bench first, on any exit."""
    build, seconds, shards = a.build, a.seconds, len(a.server_cpus.split(","))
    (port,) = lx.free_ports(1, span=shards)
    data = tempfile.mkdtemp(dir=a.data_root or work)
    t = pa.tls_args(f"{ca.dir}/node") if tls else []
    mask = ["taskset", "-c", a.server_mask] if a.server_mask else []
    slog = open(log + ".server.log", "w")
    blog = open(log + ".bench.log", "w")
    srv = subprocess.Popen([*mask, f"{build}/snc_server", "--shards", str(shards), "--cpus", a.server_cpus,
                            "--objects", "200000", "--data-dir", data, "--port", str(port), *map(str, t)],
                           stdout=slog, stderr=subprocess.STDOUT)
    ports = [port + i for i in range(shards)]
    stop, done = threading.Event(), threading.Event()
    workers, samples, err, nb = [], [], [], None
    procs = {"server": srv.pid, "runner": os.getpid()}
    sm = threading.Thread(target=sample, args=(procs, workers, done, samples, err))
    try:
        lx.wait(lambda: all(p in lx.listening() for p in ports), "client ports")
        f0 = time.monotonic_ns()
        if flooded:
            for _ in range(2):
                n = dict.fromkeys(COUNTS, 0)
                workers.append((threading.Thread(target=flood, args=(ports, stop, n, a.flood_rate / 2)), n))
            for w, _ in workers:
                w.start()
        b = ["--tls-dir", f"{ca.dir}/app", "--cluster-name", "lab"] if tls else []
        nb = subprocess.Popen([f"{build}/net_bench", "--port", str(port), "--threads", "1", "--cpus", a.bench_cpu,
                               "--objects", "100000", "--seconds", str(seconds), "--depth", "12", "--reads", "0",
                               *b], stdout=blog, stderr=subprocess.STDOUT)
        procs["bench"] = nb.pid
        sm.start()
        rc = nb.wait(timeout=seconds * 4 + 120)
        stop.set()
        for w, _ in workers:
            w.join()
        f1 = time.monotonic_ns()
        done.set()
        sm.join()
        blog.flush()
        out = open(log + ".bench.log").read()
        if rc != 0:
            raise RuntimeError(f"net_bench exit {rc}: {out[-500:]}")
        lo, hi = map(int, out.split("window: steady ns ")[1].split()[:2])
        r = {"tls": tls, "flood": flooded, "ops_s": float(out.split("ops/s ")[1].split()[0]),
             "p99_ns": float(out.split(" p99 ")[1].split()[0]), "window_ns": [lo, (lo + hi) // 2, hi],
             "flood_ns": [f0, f1] if flooded else None}
        bad = list(err)
        if tls:
            slog.flush()
            for what, text in (("net_bench", out), ("snc_server", open(log + ".server.log").read())):
                if f"tls: {a.openssl} " not in text and f", {a.openssl} " not in text:
                    bad.append(f"{what} TLS line lacks {a.openssl}")
        if flooded:
            r["flood_counts"] = [dict(n) for _, n in workers]
            r["flood_window"], why = flood_window(samples, lo, hi, a.flood_rate)
            bad += why
        bad += placement(a, samples, tls, lo, hi)
        r["incomplete"] = bad
        r["placement"] = samples
        return r
    finally:
        stop.set()
        done.set()
        if nb is not None and nb.poll() is None:
            nb.kill()
            nb.wait()
        for w, _ in workers:
            w.join()
        if sm.is_alive():
            sm.join()
        srv.terminate()
        try:
            srv.wait(timeout=30)
        except subprocess.TimeoutExpired:
            srv.kill()
            srv.wait()
        slog.close()
        blog.close()
        shutil.rmtree(data, ignore_errors=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("build")
    ap.add_argument("out")
    ap.add_argument("--approved", required=True)
    ap.add_argument("--reps", type=int, default=5)
    ap.add_argument("--seconds", type=float, default=10)
    ap.add_argument("--flood", action="store_true")
    ap.add_argument("--server-cpus", default="0,1")
    ap.add_argument("--server-mask")
    ap.add_argument("--bench-cpu", default="2")
    ap.add_argument("--data-root")
    ap.add_argument("--openssl", default="OpenSSL 3.5.10")
    ap.add_argument("--flood-rate", type=float, default=11600)
    a = ap.parse_args()
    os.makedirs(a.out, exist_ok=True)
    env, bad = preflight(a)
    os.makedirs(os.path.join(a.out, "logs"), exist_ok=True)
    print(json.dumps(env), *bad, sep="\n", flush=True)
    work = tempfile.mkdtemp(prefix="snc-tlscost-")
    runs, med, verdict = [], {}, {}
    modes = [(False, False), (True, False)] + ([(False, True), (True, True)] if a.flood else [])
    name = {m: ("tls" if m[0] else "plain") + ("+flood" if m[1] else "") for m in modes}
    try:
        if not bad:
            ca = pa.CA(work)
            ca.issue("member", "node")
            ca.issue("client", "app")
            for i in range(a.reps):
                for m in modes:
                    try:
                        r = rep(a, work, ca, *m, os.path.join(a.out, "logs", f"{i}-{name[m]}"))
                    except Exception as e:  # noqa: BLE001
                        bad.append(f"rep {i} {name[m]}: {e!r}")
                        break
                    r["rep"], r["mode"] = i, name[m]
                    runs.append(r)
                    bad += [f"rep {i} {name[m]}: {x}" for x in r["incomplete"]]
                    print(json.dumps({x: y for x, y in r.items() if x != "placement"}), flush=True)
                if len(runs) != (i + 1) * len(modes):
                    break
        if len(runs) == a.reps * len(modes):
            for m in modes:
                sel = [r for r in runs if r["mode"] == name[m]]
                med[name[m]] = {}
                for q in ("ops_s", "p99_ns"):
                    xs = [r[q] for r in sel]
                    med[name[m]].update({q: statistics.median(xs), q + "_min": min(xs), q + "_max": max(xs),
                                         q + "_cv": statistics.pstdev(xs) / statistics.mean(xs)})
                if m[1]:
                    for q in ("attempts_s", "hellos_s", "connected_s"):
                        med[name[m]]["flood_" + q] = statistics.median(r["flood_window"].get(q, 0) for r in sel)
            for k in med:
                base = "plain+flood" if k == "tls+flood" else "plain"
                if k != base:
                    med[k]["ops_ratio"] = med[k]["ops_s"] / med[base]["ops_s"]
                    med[k]["p99_ratio"] = med[k]["p99_ns"] / med[base]["p99_ns"]
            if a.flood:
                for q in ("attempts_s", "hellos_s"):
                    p, t = med["plain+flood"]["flood_" + q], med["tls+flood"]["flood_" + q]
                    if min(p, t) < 1000 or not 0.75 <= t / p <= 1.25:
                        bad.append(f"floods not matched in the window: {q} plain {p:.0f}, TLS {t:.0f}")
            verdict = {k: "PASS" if med[k]["ops_ratio"] >= 0.90 and med[k]["p99_ratio"] <= 1.10 else "FAIL"
                       for k in ("tls", "tls+flood") if k in med}
            print(json.dumps(med, indent=1))
        elif not bad:
            bad.append("not every rep ran")
        if bad:
            verdict = {k: "INCOMPLETE" for k in ("tls", "tls+flood")[:2 if a.flood else 1]}
            print("INCOMPLETE:", *bad, sep="\n  ")
        print("VERDICT", json.dumps(verdict), flush=True)
    finally:
        with open(os.path.join(a.out, "tls_cost.json"), "w") as f:
            json.dump({"env": env, "incomplete": bad, "runs": runs, "medians": med, "verdict": verdict,
                       "args": vars(a)}, f, indent=1)
        shutil.rmtree(work, ignore_errors=True)
    sys.exit(3 if bad else 0)


if __name__ == "__main__":
    main()
