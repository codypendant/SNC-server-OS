#!/usr/bin/env python3
"""Duet 837b probe f1: the start floor alone. WRITER (rust = first build given, or cxx) runs with --checkpoint-s 3:
net_bench creates and deposits for 1 s, then 200 of those objects are deleted, then a checkpoint is taken (idle) and it
is stopped. The deletes are below the start and in no image. Each stream whose highest image LSN is below start-1 is cut
from maxImg+1 (records zeroed, later segments deleted): above every image, below the start.
Each Rust build starts a copy; if it starts, net_bench creates 100 new objects and only reads them (ack log), SIGTERM, the same build starts again
and every new acknowledged account is checked (snc.py judge).
Usage: f1_floor_only.py WT BUILD SHARDS WRITER NAME=RSBIN..."""
import glob, os, shutil, signal, subprocess, sys, time
import importlib.util

spec = importlib.util.spec_from_file_location("d1", os.path.join(os.path.dirname(os.path.abspath(__file__)), "d1_damage.py"))
d1 = importlib.util.module_from_spec(spec)
WT, BUILD, SHARDS, WRITER = sys.argv[1:5]
BINS = [a.split("=", 1) for a in sys.argv[5:]]
sys.argv = [sys.argv[0], WT, BUILD, "x", "x", SHARDS]
spec.loader.exec_module(d1)
from snc import bounds, judge, read_all  # noqa

work = "/tmp/duet837b/work/f1"
shutil.rmtree(work, ignore_errors=True)
os.makedirs(work)
auth = d1.witness_state.Authority(BUILD, work)
log = open(f"{work}/server.log", "a")


def start(binary, d, extra=()):
    port = d1.free_ports(1, span=16)[0]
    p = subprocess.Popen([binary, "--shards", SHARDS, "--port", str(port), "--admin-port", str(port + 15), "--data-dir", d,
                          *extra, *auth.args], stdout=log, stderr=subprocess.STDOUT)
    if d1.serving(p, [port, port + 15]):
        return p, port
    p.kill(); p.wait()
    return None, port


def stop(p):
    p.send_signal(signal.SIGTERM)
    p.wait(60)


def delete(port, x):
    import socket, struct
    with socket.create_connection(("127.0.0.1", port), 5) as s:
        s.settimeout(10)
        s.sendall(struct.pack("<IBBHIIQQQQ", 48, 3, 0, 0, 0, 0, 0, int(x[:16], 16), int(x[16:], 16), 0))
        buf = b""
        while len(buf) < 48:
            buf += s.recv(4096)
        return struct.unpack_from("<H", buf, 6)[0]


try:
    base = f"{work}/base"
    WR = BINS[0][1] if WRITER == "rust" else f"{BUILD}/snc_server"
    p, port = start(WR, base, ["--checkpoint-s", "3"])
    acks0 = f"{work}/acks0"
    subprocess.run([f"{BUILD}/net_bench", "--port", str(port), "--threads", "2", "--objects", "2000", "--seconds", "1",
                    "--transfer", "0", "--depth", "32", "--reads", "100", "--start-balance", "0", "--ack-log", acks0], stdout=subprocess.DEVNULL,
                   stderr=subprocess.DEVNULL)
    far = time.time_ns() + 10**18
    ids0 = sorted(bounds(acks0, far, far, 1000, far)[0])
    st = [delete(port, x) for x in ids0[:200]]
    print("200 deletes, statuses", {v: st.count(v) for v in set(st)}, flush=True)
    time.sleep(5)
    stop(p)
    m = d1.Man(open(f"{d1.ckpt_dir(base)}/manifest", "rb").read())
    imgs = []
    for s in range(int(SHARDS)):
        body = open(f"{d1.ckpt_dir(base)}/part-{s:03d}.ckpt", "rb").read()[d1.BLOCK:d1.BLOCK + m.part(s)[1]]
        ls = [int.from_bytes(r[8:16], "little") for r in d1.records(body)]
        imgs.append((len(ls), max(ls or [0])))
    print("start_lsn", m.start, "images (count, max lsn)", imgs, flush=True)
    for back in ("maxImg+1",):
        for name, rs in BINS:
            d = f"{work}/{name}"
            shutil.copytree(base, d, symlinks=True)
            for s in range(int(SHARDS)):
                k = imgs[s][1] + 1
                if k >= m.start[s]:
                    continue
                h = d1.seg_holding(d, s, k)
                [os.remove(q) for q in d1.segs(d, s) if q > h]
                d1.zero_from_lsn(h, k)
            p, port = start(rs, d)
            if p is None:
                print(f"cut from {back} | {name}: REFUSED [{open(f'{work}/server.log').read().strip().splitlines()[-1][:200]}]",
                      flush=True)
                continue
            acks = f"{work}/acks-{name}-{back}"
            subprocess.run([f"{BUILD}/net_bench", "--port", str(port), "--threads", "1", "--objects", "100", "--seconds", "1",
                            "--transfer", "0", "--depth", "8", "--reads", "100", "--start-balance", "0", "--ack-log", acks],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            stop(p)
            far = time.time_ns() + 10**18
            acc, total, _ = bounds(acks, far, far, 1000, far)
            p, port = start(rs, d)
            if p is None:
                print(f"cut from {back} | {name}: started, but REFUSED its own restart", flush=True)
                continue
            got = read_all(port, sorted(acc))
            bad = [b for b in judge(acc, total, got, 1000) if b[1:] == ('missing',)]
            stop(p)
            p2, port = start(f"{BUILD}/snc_server", d)
            bad_c = [b for b in judge(acc, total, read_all(port, sorted(acc)), 1000) if b[1:] == ('missing',)] if p2 else None
            if p2:
                stop(p2)
            print(f"cut from {back} | {name}: started; {len(acc)} new acknowledged accounts; after its own restart "
                  f"{len(bad)} missing; C++ then: {'REFUSED' if bad_c is None else str(len(bad_c)) + ' missing'}", flush=True)
finally:
    log.close()
    auth.stop()
