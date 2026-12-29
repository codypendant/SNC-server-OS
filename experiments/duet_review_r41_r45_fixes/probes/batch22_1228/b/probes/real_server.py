#!/usr/bin/env python3
"""Duet probe for PR 834: a real C++ snc_server under snc_load, SIGKILLed; the largest flush of its log is then torn
out of order (opening and closing blocks kept, middle blocks zero), as if the crash had come during it.
Usage: real_server.py REPO BUILD WORK KILLS NAME=READER..."""
import collections, glob, os, random, shutil, signal, struct, subprocess, sys, threading, time

REPO, BUILD, WORK, KILLS = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4])
readers = dict(a.split("=", 1) for a in sys.argv[5:])
sys.path.insert(0, f"{REPO}/tests")
import test_fail_closed as fc  # noqa: E402
import witness_state  # noqa: E402
from ports import free_ports  # noqa: E402

BLOCK, FRAME = 4096, 72
rng = random.Random(8342)


def start(d, auth):
    base, (admin,) = free_ports(8)[0], free_ports(1)
    p = subprocess.Popen([f"{BUILD}/snc_server", "--shards", "1", "--port", str(base), "--admin-port", str(admin),
                          "--data-dir", d, "--checkpoint-s", "0", *auth.args], stdout=subprocess.PIPE,
                         stderr=subprocess.STDOUT, text=True)
    out = ""
    for line in p.stdout:
        out += line
        if line.startswith("space uuid "):
            fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin port")
            threading.Thread(target=p.stdout.read, daemon=True).start()
            return p, base
    raise SystemExit("no start: " + out)


def frames(b):
    import re
    out = []
    for mm in re.finditer(rb"\x48\x00\x00\x00", b):
        at = mm.start() - 4
        if at < BLOCK or at % 8 or at + FRAME > len(b):
            continue
        if struct.unpack_from("<I", b, at + 4)[0] == FRAME and struct.unpack_from("<H", b, at + 16)[0] == 6 \
                and struct.unpack_from("<I", b, at + 52)[0] == 16:
            out.append((at, struct.unpack_from("<Q", b, at + 8)[0], struct.unpack_from("<Q", b, at + 56)[0]))
    return out


def main():
    os.makedirs(WORK, exist_ok=True)
    auth = witness_state.Authority(BUILD, WORK)
    d = f"{WORK}/d"
    if os.path.exists(d):
        KILLS_ = 0
    else:
        KILLS_ = KILLS
    try:
        for k in range(KILLS_):
            p, base = start(d, auth)
            if k == 0:
                r = subprocess.run([f"{BUILD}/snc_load", "create", "--connect", f"127.0.0.1:{base}", "--accounts",
                                    "400", "--ids", f"{WORK}/ids"], capture_output=True, text=True)
                assert r.returncode == 0, r.stdout + r.stderr
            load = subprocess.Popen([f"{BUILD}/snc_load", "run", "--connect", f"127.0.0.1:{base}", "--ids",
                                     f"{WORK}/ids", "--seconds", "30", "--threads", "16", "--depth", "128",
                                     "--out", f"{WORK}/load{k}"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            time.sleep(rng.uniform(3, 6))
            p.send_signal(signal.SIGKILL); p.wait()
            load.kill(); load.wait()
    finally:
        auth.stop()
    table = collections.defaultdict(collections.Counter)
    biggest = []
    for seg in sorted(glob.glob(f"{d}/wal/s000/*.wal"))[:3]:  # the first three segments, so that a read stays short
        b = open(seg, "rb").read()
        fr = frames(b)
        pairs = [(fr[i], fr[i + 1]) for i in range(0, len(fr) - 1) if fr[i][1:] == fr[i + 1][1:]]
        for o, c in pairs:
            biggest.append((c[0] + FRAME - o[0], seg, o, c))
    biggest.sort(reverse=True)
    print(f"(first three segments) flushes found: {len(biggest)}; largest five (bytes): {[x[0] for x in biggest[:5]]}")
    for size, seg, o, c in biggest[:1]:
        whole = open(seg, "rb").read()
        cut = (c[0] + FRAME + BLOCK - 1) // BLOCK * BLOCK
        b0, b1 = o[0] // BLOCK, (c[0] + FRAME - 1) // BLOCK
        mids = list(range(b0 + 1, b1))
        need = o[1] - 1
        cases = [("whole, everything after it gone", [])]
        cases += [("hole of 1 middle block", [m]) for m in (mids if len(mids) <= 40 else rng.sample(mids, 15))]
        if mids:
            cases.append(("all middle blocks", mids))
            cases += [("scattered middle blocks", [m for m in mids if rng.random() < 0.5] or mids[:1]) for _ in range(10)]
        for kind, holes in cases:
            img = f"{WORK}/img"
            if os.path.exists(img):
                shutil.rmtree(img)
            shutil.copytree(d, img, copy_function=os.link)
            # Later segments and everything after this flush did not happen yet.
            for later in sorted(glob.glob(f"{img}/wal/s000/*.wal")):
                if os.path.basename(later) > os.path.basename(seg):
                    os.unlink(later)
            image = bytearray(whole)
            image[cut:] = bytes(len(image) - cut)
            for m in holes:
                image[m * BLOCK:(m + 1) * BLOCK] = bytes(BLOCK)
            os.unlink(f"{img}/wal/s000/{os.path.basename(seg)}")
            open(f"{img}/wal/s000/{os.path.basename(seg)}", "wb").write(image)
            res = []
            for n, r in readers.items():
                out = subprocess.run(r.split(), input=img + "\n", capture_output=True, text=True).stdout.strip()
                v = "refused" if not out.startswith("ok") else ("start" if int(out.split()[1]) >= need else "LOST")
                res.append(f"{n}={v}")
            table[f"flush of {size} bytes ({b1 - b0 + 1} blocks): {kind}"][" ".join(res)] += 1
    for k in table:
        print(k)
        for v, n in table[k].items():
            print(f"   {n:4} {v}")


main()
