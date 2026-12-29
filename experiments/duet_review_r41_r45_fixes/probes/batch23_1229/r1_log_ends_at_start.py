#!/usr/bin/env python3
"""Duet 837 probe r1: a stream's log ends exactly at the checkpoint's start_lsn - 1 (records from start_lsn on zeroed,
later segments deleted: the newest flushes lost, S2-5's stated limit), while the checkpoint's images hold objects
written after start_lsn. Each engine starts it; every account is read one GET at a time with a 3 s timeout:
answered / NOT_FOUND / no answer. Then 200 new deposits to other accounts, and the unanswered ones are read again.
Usage: r1_log_ends_at_start.py WT BUILD RSBIN BASE SHARDS"""
import os, shutil, socket, struct, subprocess, sys, time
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


def main():
    import glob, re
    work = "/tmp/duet837/work/r1"
    shutil.rmtree(work, ignore_errors=True)
    os.makedirs(work)
    st = glob.glob(f"{BASE}/authority-*.state")[0]
    aport = int(re.search(r"authority-(\d+)\.state", st).group(1))
    shutil.copy(st, f"{work}/authority-{aport}.state")
    auth = d1.witness_state.Authority(BUILD, work, aport)
    far = time.time_ns() + 10**18
    acc3, _, _ = bounds(f"{BASE}/acks3", far, far, 1000, far)
    ids = sorted(acc3)
    m = d1.Man(open(f"{d1.ckpt_dir(BASE + '/base3')}/manifest", "rb").read())
    try:
        for eng, binary in (("Rust", RS), ("C++", f"{BUILD}/snc_server")):
            d = f"{work}/{eng}"
            shutil.copytree(f"{BASE}/base3", d, symlinks=True)
            for s in range(int(SHARDS)):
                h = d1.seg_holding(d, s, m.start[s])
                [os.remove(p) for p in d1.segs(d, s) if p > h]
                d1.zero_from_lsn(h, m.start[s])
            port = d1.free_ports(1, span=16)[0]
            log = open(f"{work}/{eng}.log", "w")
            p = subprocess.Popen([binary, "--shards", SHARDS, "--port", str(port), "--admin-port", str(port + 15), "--data-dir", d,
                                  *auth.args], stdout=log, stderr=subprocess.STDOUT)
            if not d1.serving(p, [port, port + 15]):
                print(eng, "REFUSED", open(f"{work}/{eng}.log").read()[-200:])
                p.kill(); p.wait()
                continue
            res = {}
            for x in ids[::10]:
                res[x] = get(port, x, 3)
            c = {}
            for v in res.values():
                c[v] = c.get(v, 0) + 1
            print(eng, "run-3 accounts, every 10th, first read:", c, flush=True)
            hung = [x for x, v in res.items() if v == "no answer"]
            # new writes: deposits by net_bench on fresh accounts
            subprocess.run([f"{BUILD}/net_bench", "--port", str(port), "--threads", "1", "--objects", "200", "--seconds", "1",
                            "--transfer", "0", "--depth", "8", "--reads", "0"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                           timeout=60)
            c2 = {}
            for x in hung:
                v = get(port, x, 3)
                c2[v] = c2.get(v, 0) + 1
            print(eng, "  the unanswered ones after ~new writes:", c2, flush=True)
            p.terminate()
            try:
                p.wait(30)
                print(eng, "  stopped on SIGTERM")
            except subprocess.TimeoutExpired:
                print(eng, "  DID NOT STOP within 30 s of SIGTERM")
                p.kill(); p.wait()
            print(eng, "  log:", [l.strip() for l in open(f"{work}/{eng}.log") if "durable_lsn" in l or "torn" in l][:2])
    finally:
        auth.stop()


sys.argv = [sys.argv[0], WT, BUILD, RS, BASE, SHARDS]
main()
