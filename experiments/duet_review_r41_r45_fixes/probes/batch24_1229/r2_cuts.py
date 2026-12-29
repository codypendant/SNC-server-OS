#!/usr/bin/env python3
"""Duet 837b probe r2 (r1 extended): in every stream of BASE/base3, the log is cut (records from LSN k on zeroed, later
segments deleted) at k = start-1, start, start+1, maxImg, maxImg+1, where maxImg is the stream's highest image LSN in the
checkpoint's part. Each engine starts each case; then every 5th run-3 account is read one GET at a time (3 s timeout),
and the server is stopped by SIGTERM. Usage: r2_cuts.py WT BUILD RSBIN BASE SHARDS"""
import glob, os, re, shutil, socket, struct, subprocess, sys, time
import importlib.util

spec = importlib.util.spec_from_file_location("d1", os.path.join(os.path.dirname(os.path.abspath(__file__)), "d1_damage.py"))
d1 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(d1)
WT, BUILD, RS, BASE, SHARDS = sys.argv[1:6]
from snc import bounds  # noqa

GET, EXEC = 1006, 1


def get(port, x, timeout):
    with socket.create_connection(("127.0.0.1", port), 5) as s:
        s.settimeout(timeout)
        s.sendall(struct.pack("<IBBHIIQQQQ", 48, EXEC, 0, 0, GET, 0, 0, int(x[:16], 16), int(x[16:], 16), 0))
        buf = b""
        try:
            while len(buf) < 48:
                b = s.recv(4096)
                if not b:
                    return "closed"
                buf += b
        except TimeoutError:
            return "no answer"
        return {0: "ok", 1: "not found"}.get(struct.unpack_from("<H", buf, 6)[0], "other")


def max_image(base, s, m):
    p = open(f"{d1.ckpt_dir(base)}/part-{s:03d}.ckpt", "rb").read()
    body = p[d1.BLOCK:d1.BLOCK + m.part(s)[1]]
    return max([struct.unpack_from("<Q", r, 8)[0] for r in d1.records(body)] or [0])


def main():
    work = f"/tmp/duet837b/work/r2-{os.path.basename(BASE)}"
    shutil.rmtree(work, ignore_errors=True)
    os.makedirs(work)
    st = glob.glob(f"{BASE}/authority-*.state")[0]
    aport = int(re.search(r"authority-(\d+)\.state", st).group(1))
    shutil.copy(st, f"{work}/authority-{aport}.state")
    auth = d1.witness_state.Authority(BUILD, work, aport)
    far = time.time_ns() + 10**18
    ids = sorted(bounds(f"{BASE}/acks3", far, far, 1000, far)[0])
    b3 = BASE + "/base3"
    m = d1.Man(open(f"{d1.ckpt_dir(b3)}/manifest", "rb").read())
    mi = [max_image(b3, s, m) for s in range(int(SHARDS))]
    print("start_lsn", m.start, "max image lsn", mi, flush=True)
    cases = {
        "ends at start-2 (zero from start-1)": lambda s: m.start[s] - 1,
        "ends at start-1 (zero from start)": lambda s: m.start[s],
        "ends at start (zero from start+1)": lambda s: m.start[s] + 1,
        "ends at maxImg-1 (zero from maxImg)": lambda s: mi[s],
        "ends at maxImg (zero from maxImg+1)": lambda s: mi[s] + 1,
    }
    try:
        for cname, k in cases.items():
            for eng, binary in (("Rust", RS), ("C++", f"{BUILD}/snc_server")):
                d = f"{work}/{eng}"
                shutil.rmtree(d, ignore_errors=True)
                shutil.copytree(b3, d, symlinks=True)
                cut = []
                for s in range(int(SHARDS)):
                    h = d1.seg_holding(d, s, k(s))
                    [os.remove(p) for p in d1.segs(d, s) if p > h]
                    cut.append((k(s), d1.zero_from_lsn(h, k(s))))
                port = d1.free_ports(1, span=16)[0]
                lp = f"{work}/{eng}.log"
                log = open(lp, "w")
                p = subprocess.Popen([binary, "--shards", SHARDS, "--port", str(port), "--admin-port", str(port + 15),
                                      "--data-dir", d, *auth.args], stdout=log, stderr=subprocess.STDOUT)
                if not d1.serving(p, [port, port + 15]):
                    p.kill(); p.wait()
                    print(f"{cname} | {eng}: REFUSED [{open(lp).read().strip().splitlines()[-1][:220]}]", flush=True)
                    continue
                c = {}
                for x in ids[::5]:
                    v = get(port, x, 3)
                    c[v] = c.get(v, 0) + 1
                p.terminate()
                try:
                    p.wait(30)
                    stop = "stopped on SIGTERM"
                except subprocess.TimeoutExpired:
                    stop = "DID NOT STOP in 30 s"
                    p.kill(); p.wait()
                print(f"{cname} | {eng}: started, reads {c}, {stop}; first zeroed lsn per stream {cut}", flush=True)
    finally:
        auth.stop()


main()
