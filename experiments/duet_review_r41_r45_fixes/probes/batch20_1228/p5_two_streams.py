"""Duet probe p5: a real 2-shard C++ snc_server under pipelined creates (with disk noise), SIGKILLed mid-load, K runs.
Each stream checked as killed (healthy, a process kill), then each stream's last flush torn at 20 random 512-byte cuts
and 20 random missing sectors (healthy), then 2 damage controls per stream (a sector of the previous flush zeroed with the
last flush whole; the same with the last flush's frames zeroed). Rule C and K by rulec_check.py, per stream."""
import collections, glob, os, random, shutil, signal, socket, struct, subprocess, sys, tempfile, threading, time
sys.path.insert(0, sys.argv[2])
import witness_state, test_fail_closed as fc
from ports import free_ports
sys.path.insert(0, "/tmp/duet827c/out/probes")
import rulec_check as rc
BUILD, RUNS = sys.argv[1], int(sys.argv[3])
rng = random.Random(8275)
tab = collections.defaultdict(collections.Counter)
args = struct.pack("<qQBB6s64s96s", 1000000, 1, 1, 1, b"", b"e", b"n")
req = struct.pack("<IBBHIIQ16sQ", 48 + len(args), 2, 0, 0, fc.ACCOUNT, 0, 1, b"\0" * 16, 0) + args
def load(port, n, stop):
    try:
        s = socket.create_connection(("127.0.0.1", port)); s.settimeout(5)
        for _ in range(n // 1000):
            if stop.is_set(): break
            s.sendall(req * 1000)
            try: s.recv(1 << 20)
            except Exception: pass
    except Exception: pass
def flushes(buf, nonce):
    fr = [f for f in rc.frames(buf) if f[3] == nonce]
    by = collections.defaultdict(list)
    for at, a, z, _ in fr: by[(a, z)].append(at)
    return sorted((ats[0], ats[-1], a, z) for (a, z), ats in by.items() if len(ats) == 2)
def note(kind, v, expect):
    for k in ("C",):
        w = "accept" if v[k][0] == "ok" else "refuse"
        tab[kind][k, w + ("" if w == expect else "!UNEXPECTED")] += 1
for run in range(RUNS):
    work = tempfile.mkdtemp(prefix="p5-", dir="/tmp/duet827c/work")
    auth = witness_state.Authority(BUILD, work)
    d = f"{work}/d"
    base, (admin,) = free_ports(8)[0], free_ports(1)
    noise = subprocess.Popen(["dd", "if=/dev/zero", f"of={work}/noise", "bs=4M", "count=200", "conv=fsync"], stderr=subprocess.DEVNULL)
    p = subprocess.Popen([f"{BUILD}/snc_server", "--shards", "2", "--port", str(base), "--admin-port", str(admin), "--data-dir", d,
                          "--checkpoint-s", "0", *auth.args], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    for line in p.stdout:
        if line.startswith("space uuid "): break
    threading.Thread(target=p.stdout.read, daemon=True).start()
    fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin")
    stop = threading.Event()
    ts = [threading.Thread(target=load, args=(base + (i % 2), 200000, stop), daemon=True) for i in range(6)]
    [t.start() for t in ts]
    time.sleep(rng.uniform(0.5, 3.0))
    p.send_signal(signal.SIGKILL); p.wait(); stop.set(); noise.kill(); noise.wait()
    for s in ("s000", "s001"):
        segs = rc.segments(f"{d}/wal/{s}")
        note(f"as killed, stream {s}", rc.verdicts(f"{d}/wal/{s}", only=("C",)), "accept")
        path = segs[-1][1]
        orig = open(path, "rb").read()
        nonce = rc.u64(orig, 16)
        fl = flushes(orig, nonce)
        if len(fl) < 2:
            tab[f"skipped (fewer than 2 flushes in newest segment) {s}"]["-", "-"] += 1; continue
        (ts0, tc, _, _), (ps0, pc, _, _) = fl[-1], fl[-2]
        END = -(-(tc + 72) // 4096) * 4096
        def run_case(kind, zs, expect):
            img = bytearray(orig)
            for a, b in zs: img[a:b] = bytes(b - a)
            open(path, "r+b").write(img)
            note(kind, rc.verdicts(f"{d}/wal/{s}", only=("C",)), expect)
            open(path, "r+b").write(orig)
        for _ in range(20):
            at = ts0 + rng.randrange((END - ts0) // 512) * 512
            run_case("H last flush cut at a 512-byte sector", [(at, END)], "accept")
            at = ts0 + rng.randrange((END - ts0) // 512) * 512
            run_case("H last flush, one sector missing", [(at, at + 512)], "accept")
        sec = ps0 + 512 * (1 + rng.randrange(max(1, (pc - ps0) // 512 - 1)))
        if sec + 512 <= pc:
            run_case("D previous flush sector zeroed, last flush whole", [(sec, sec + 512)], "refuse")
            run_case("D same, last flush's frames zeroed", [(sec, sec + 512), (ts0, ts0 + 72), (tc, tc + 72)], "refuse")
        tab[f"sizes: last flush MiB"][s, f"{(END - ts0) / 2**20:.2f}"] += 1
    auth.stop(); shutil.rmtree(work)
for k, c in tab.items():
    print(f"{k:55}", "  ".join(f"{n}:{w} {v}" for (n, w), v in sorted(c.items())))
