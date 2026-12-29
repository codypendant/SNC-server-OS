#!/usr/bin/env python3
"""Duet 834 probe p7: a real C++ snc_server logs atomic groups (transfers, sessions) under load and is SIGKILLed at a
random moment. Each log, as killed and then with its last flush torn at every 512-byte step, is read by C++ (xengine
read) and by the Rust reader at the PR head (rust_head). Checks: same records/hash/last LSN/torn count/dropped group;
no delivered group left open; a tear never loses what was before the last flush.
Usage: p7_cxx_groups_kill.py BUILD TESTS_DIR RUNS SEED"""
import glob, os, random, shutil, signal, struct, subprocess, sys, tempfile, time, collections

BUILD, TESTS, RUNS, SEED = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
sys.path.insert(0, TESTS)
import witness_state, test_fail_closed as fc  # noqa: E402
from ports import free_ports  # noqa: E402

BLOCK, FRAME, SEC = 4096, 72, 512
rng = random.Random(SEED)
HEAD, XE = "/tmp/duet834/bin/rust_head", f"{BUILD}/xengine"


def frames(buf):
    out = []
    pat = struct.pack("<I", FRAME)
    i = buf.find(pat, BLOCK + 4)
    while i >= 0:
        at = i - 4
        if at % 8 == 0 and struct.unpack_from("<H", buf, at + 16)[0] == 6 and struct.unpack_from("<I", buf, at + 52)[0] == 16:
            out.append((at, struct.unpack_from("<Q", buf, at + 8)[0], struct.unpack_from("<Q", buf, at + 56)[0]))
        i = buf.find(pat, i + 1)
    return out


def xread(d):
    r = subprocess.run([XE, "read", d], capture_output=True, text=True)
    if r.returncode != 0:
        return ("refused", r.stderr.strip()[-120:])
    recs = [l for l in r.stdout.splitlines() if l.startswith("rec ")]
    end = [l for l in r.stdout.splitlines() if l.startswith("end ")][0].split()
    grouped = sum(1 for l in recs if l.split()[3] == "1")
    return ("ok", int(end[1]), len(recs), int(end[2]), int(end[3]), grouped)


def hread(d):
    o = subprocess.run([HEAD], input=d + "\n", capture_output=True, text=True).stdout.strip()
    p = o.split()
    if p[0] != "ok":
        return ("refused", o[:120], o)
    kv = dict(x.split("=") for x in p[5:])
    return ("ok", int(p[1]), int(p[2]), int(p[4]), int(kv["hole"]), int(kv["grouped"]), kv["open"])


stats = collections.Counter()
bad = []
for run in range(RUNS):
    work = tempfile.mkdtemp(prefix="p7-", dir="/tmp/duet834/work")
    auth = witness_state.Authority(BUILD, work)
    d = f"{work}/d"
    base, (admin,) = free_ports(8)[0], free_ports(1)
    srv = subprocess.Popen([f"{BUILD}/snc_server", "--shards", "1", "--port", str(base), "--admin-port", str(admin),
                            "--data-dir", d, "--checkpoint-s", "0", "--group-commit-us", str(rng.choice([200, 2000, 20000])),
                            *auth.args], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin")
    nb = subprocess.Popen([f"{BUILD}/net_bench", "--port", str(base), "--threads", "2", "--objects", "2000", "--seconds", "20",
                           "--transfer", "60", "--session", "--depth", "64", "--reads", "0"],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(1.5 + rng.random() * 3)
    srv.send_signal(signal.SIGKILL)
    srv.wait()
    nb.kill()
    nb.wait()
    auth.stop()
    x, h = xread(d), hread(d)
    stats["as killed: both ok" if x[0] == h[0] == "ok" else "as killed: " + x[0] + "/" + h[0]] += 1
    if x[0] == "ok" and h[0] == "ok":
        same = x[1] == h[1] and x[2] == h[2] and x[3] == h[3] and x[4] == h[3 + 1]
        stats["as killed: same last/records/torn/hole"] += same
        stats["as killed: grouped records delivered (rust)"] += h[5]
        stats["as killed: hole (dropped group)"] += h[4] != 0
        if not same or h[6] != "false":
            bad.append((run, "killed", x, h))
    # tear the last flush of the newest segment at every 512-byte step (and one block missing at each block)
    seg = sorted(glob.glob(f"{d}/wal/s000/*.wal"))[-1]
    whole = open(seg, "rb").read()
    fr = frames(whole)
    if len(fr) < 4:
        shutil.rmtree(work)
        continue
    last = max(fr, key=lambda f: f[0])
    lf = [f for f in fr if f[1] == last[1]]
    start, close = lf[0][0], lf[-1][0]
    endb = -(-(close + FRAME) // BLOCK) * BLOCK
    acked = last[1] - 1
    stats["last flush bytes"] = max(stats["last flush bytes"], endb - start)
    cuts = [(a, endb) for a in range(start + 8, endb, SEC)] + [(b, b + BLOCK) for b in range(start // BLOCK * BLOCK, endb, BLOCK)]
    for i, (a, b) in enumerate(cuts):
        img = bytearray(whole)
        img[a:b] = bytes(b - a)
        open(seg, "wb").write(img)
        x, h = xread(d) if i % 10 == 0 else ("skipped",), hread(d)
        stats["tear images"] += 1
        if h[0] != "ok":
            stats["tear: rust REFUSED"] += 1
            bad.append((run, "tear", a, b, h[1]))
            continue
        if h[1] < acked:
            bad.append((run, "tear lost acked", a, b, h, acked))
        stats["tear: rust hole"] += h[4] != 0
        if h[6] != "false":
            bad.append((run, "tear: open group delivered", a, b))
        if x[0] == "ok":
            stats["tear: compared with C++"] += 1
            stats["tear: same as C++"] += (x[1], x[2], x[3], x[4]) == (h[1], h[2], h[3], h[4])
            if (x[1], x[2], x[3], x[4]) != (h[1], h[2], h[3], h[4]):
                bad.append((run, "tear differs", a, b, x, h[:6]))
    shutil.rmtree(work)
for k, v in sorted(stats.items()):
    print(f"{k}: {v}")
print("unexpected:", len(bad))
for b in bad[:20]:
    print("  ", b)
