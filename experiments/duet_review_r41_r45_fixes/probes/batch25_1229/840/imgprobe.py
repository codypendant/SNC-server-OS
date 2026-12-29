#!/usr/bin/env python3
"""Power-cut style images after deletions: deleted segments come back in every subset; both engines start on each.
Usage: imgprobe.py WT BUILD RS_SERVER WORK"""
import itertools, json, os, shutil, signal, subprocess, sys, time

wt, build, rs, work = sys.argv[1:5]
sys.path.insert(0, os.path.join(wt, "bench/durability"))
from snc import read_all, wait_port  # noqa: E402

L = os.environ["SNC_SERVER_ARGS"].split()
port = 7800


def start(engine, data):
    log = open(os.path.join(work, "server.log"), "a")
    log.write(f"=== {engine} {data}\n"); log.flush()
    cmd = ([rs, "--shards", "2", "--port", str(port), "--data-dir", data, "--checkpoint-s", "1", *L] if engine == "rust"
           else [f"{build}/snc_server", "--shards", "2", "--port", str(port), "--admin-port", str(port + 30),
                 "--data-dir", data, "--checkpoint-s", "1", *L])
    p = subprocess.Popen(cmd, stdout=log, stderr=subprocess.STDOUT)
    ok = all(wait_port(port + i, p, 30) for i in range(2))
    return p, ok


def load(data, engine, secs, acks):
    p, ok = start(engine, data)
    assert ok
    subprocess.run([f"{build}/net_bench", "--port", str(port), "--objects", "300", "--seconds", str(secs),
                    "--transfer", "0", "--reads", "0", "--ack-log", acks], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    p.send_signal(signal.SIGKILL); p.wait()


def ids_of(acks):
    return sorted({l.split()[1] for a in acks for l in open(a) if l.startswith(("c ", "a "))})


def segs(data):
    out = {}
    for s in sorted(os.listdir(os.path.join(data, "wal"))):
        out[s] = sorted(f for f in os.listdir(os.path.join(data, "wal", s)) if f.endswith(".wal"))
    return out


data = os.path.join(work, "data")
acks = []
for i, e in enumerate(["rust", "cxx", "rust", "cxx"]):
    a = os.path.join(work, f"acks{i}.log"); acks.append(a)
    load(data, e, 1.5, a)
keep = os.path.join(work, "keep")
shutil.copytree(data, keep)
before = segs(data)
results = {}
for final in ["rust", "cxx"]:
    fin = os.path.join(work, f"final-{final}")
    shutil.copytree(keep, fin)
    p, ok = start(final, fin)
    time.sleep(2.5)  # a checkpoint deletes
    ids = ids_of(acks)
    p.send_signal(signal.SIGKILL); p.wait()  # nothing written after the reads below
    after = segs(fin)
    gone = [(s, f) for s in before for f in before[s] if f not in after[s]]
    # reference: Rust on the untouched image
    ref_dir = os.path.join(work, "ref"); shutil.rmtree(ref_dir, ignore_errors=True); shutil.copytree(fin, ref_dir)
    p, ok = start("rust", ref_dir); ref = read_all(port, ids); p.terminate(); p.wait()
    tally = {"images": 0, "same": 0, "refused": 0, "differs": 0, "gone": len(gone)}
    subsets = [c for n in range(1, len(gone) + 1) for c in itertools.combinations(gone, n)]
    if len(subsets) > 40:
        subsets = subsets[:20] + subsets[-20:]
    for sub in [()] + subsets:
        for eng in ["rust", "cxx"]:
            img = os.path.join(work, "img"); shutil.rmtree(img, ignore_errors=True); shutil.copytree(fin, img)
            for s, f in sub:
                shutil.copy(os.path.join(keep, "wal", s, f), os.path.join(img, "wal", s, f))
            p, ok = start(eng, img)
            tally["images"] += 1
            if not ok:
                tally["refused"] += 1
                print("REFUSED", final, eng, sub, flush=True)
            else:
                got = read_all(port, ids)
                if got == ref:
                    tally["same"] += 1
                else:
                    tally["differs"] += 1
                    d = [x for x in ids if got[x] != ref[x]]
                    print("DIFFERS", final, eng, sub, len(d), d[:2], flush=True)
            p.kill(); p.wait()
    results[final] = tally
    print(final, json.dumps(tally), flush=True)
print("RESULT", json.dumps(results))
