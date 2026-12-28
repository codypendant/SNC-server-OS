#!/usr/bin/env python3
"""Duet 775 at c43335d3: extra empty WAL streams, lost/emptied streams, README cases, on both engines from the SAME base.
Usage: p775.py BUILD RS WORK TESTS"""
import os, shutil, signal, subprocess, sys, time, json, select
BUILD, RS, WORK, TESTS = sys.argv[1:5]
sys.argv = [sys.argv[0], BUILD]
sys.path.insert(0, TESTS)
import witness_state, test_fail_closed as fc
from ports import free_ports
CXX = f"{BUILD}/snc_server"
ENG = {"cxx": CXX, "rs": RS}
os.makedirs(WORK, exist_ok=True)
auth = witness_state.Authority(BUILD, WORK)
(port,) = free_ports(1)


def args(shards):
    return ["--shards", str(shards), "--port", str(port), *auth.args]


def start(binary, shards, d, extra=(), timeout=15):
    errf = open(f"{WORK}/err.txt", "w+")
    p = subprocess.Popen([binary, *args(shards), "--data-dir", d, *extra], stdout=subprocess.PIPE, stderr=errf, text=True)
    end = time.time() + timeout
    import threading, queue
    q = queue.Queue()
    threading.Thread(target=lambda: [q.put(l) for l in p.stdout] + [q.put(None)], daemon=True).start()
    while time.time() < end:
        try:
            line = q.get(timeout=0.2)
        except queue.Empty:
            if p.poll() is not None and q.empty():
                break
            continue
        if line is None:
            break
        if line.startswith("space uuid"):
            time.sleep(0.3)
            return p, errf
    try:
        p.wait(max(0.1, end - time.time()))
    except subprocess.TimeoutExpired:
        p.kill(); p.wait()
        errf.seek(0); e = errf.read(); errf.close()
        return "HUNG", e
    errf.seek(0); e = errf.read(); errf.close()
    return p.returncode, e


def stop(p, errf, sig=signal.SIGTERM):
    p.send_signal(sig)
    try:
        p.wait(20)
    except subprocess.TimeoutExpired:
        p.kill(); p.wait()
    errf.seek(0); e = errf.read(); errf.close()
    return p.returncode, e


def make_base(binary, shards, name, n=24):
    d = f"{WORK}/{name}"
    shutil.rmtree(d, ignore_errors=True)
    want = {}
    p, errf = start(binary, shards, d)
    assert not isinstance(p, (int, str)), (p, errf)
    for i in range(n):
        k = i % shards
        oid = fc.create_here(port + k)
        assert fc.deposit(port + k, oid, i + 1) == fc.OK
        want[oid] = (1000000 + i + 1, k)
    for oid, (b, k) in want.items():
        assert fc.balance(port + k, oid) == (fc.OK, b), (oid, fc.balance(port + k, oid), b)
    stop(p, errf, signal.SIGKILL)
    return d, want


def serve(want, shards):
    """balances read back: counts of right / wrong / not ok; then a new account and a deposit."""
    right = wrong = notok = 0
    per = {}
    for oid, (b, k) in want.items():
        try:
            st, v = fc.balance(port + (k if k < shards else 0), oid)
        except Exception as e:
            st, v = repr(e)[:40], None
        if st != fc.OK:
            per[k] = per.get(k, 0) + 1
        if st != fc.OK:
            notok += 1
        elif v == b:
            right += 1
        else:
            wrong += 1
    try:
        oid = fc.create_here(port)
        dep = fc.deposit(port, oid, 7)
        nb = fc.balance(port, oid)
        new = f"new ok={dep == fc.OK and nb == (fc.OK, 1000007)}"
    except Exception as e:
        new = f"new FAILED {type(e).__name__}: {e}"
    return f"read {right} right, {wrong} wrong, {notok} not-ok (by first shard {per}) of {len(want)}; {new}"


def last(e, d):
    ls = [l for l in e.splitlines() if l.strip()]
    return (ls[-1].replace(d, "D") if ls else "")[:200]


results = []


def case(name, base, want, damage, shards=1, extra=(), restart=True):
    row = {"case": name}
    for eng in ("cxx", "rs"):
        d = f"{WORK}/d_{eng}"
        shutil.rmtree(d, ignore_errors=True)
        if base:
            shutil.copytree(base, d, symlinks=True)
        damage(d)
        r = start(ENG[eng], shards, d, extra)
        if isinstance(r[0], (int, str)):
            row[eng] = f"REFUSED {r[0]}: {last(r[1], d)}"
            continue
        p, errf = r
        s = serve(want, shards)
        code, e = stop(p, errf)
        out = f"START+SERVE {s}; stop {code}"
        if restart:
            r2 = start(ENG[eng], shards, d, extra)
            if isinstance(r2[0], (int, str)):
                out += f"; RESTART REFUSED {r2[0]}: {last(r2[1], d)}"
            else:
                out += "; restart starts"
                stop(*r2)
        row[eng] = out
    results.append(row)
    print(f"{name}\n  C++ : {row['cxx']}\n  Rust: {row['rs']}", flush=True)


def segs(d, s):
    return sorted(n for n in os.listdir(f"{d}/wal/s{s:03d}") if n.endswith(".wal"))


def empty_stream(s):
    def f(d):
        for n in segs(d, s):
            os.unlink(f"{d}/wal/s{s:03d}/{n}")
    return f


try:
    rb1, w1 = make_base(RS, 1, "base_rs1")
    rb2, w2 = make_base(RS, 2, "base_rs2")
    cb1, cw1 = make_base(CXX, 1, "base_cxx1")
    cb2, cw2 = make_base(CXX, 2, "base_cxx2")
    for b in (rb1, rb2, cb1, cb2):
        print(b, sorted(os.listdir(b)), {s: os.listdir(f"{b}/wal/{s}") for s in os.listdir(f"{b}/wal")}, flush=True)
    if os.environ.get("ONLY") == "lost":
        for btag, b1, b2, ww1, ww2 in (("rs", rb1, rb2, w1, w2), ("cxx", cb1, cb2, cw1, cw2)):
            case(f"{btag}2 intact (shards 2)", b2, ww2, lambda d: None, shards=2)
            case(f"{btag}2 intact, started --shards 1", b2, ww2, lambda d: None, shards=1)
            case(f"{btag}2 wal/s001 emptied (shards 2)", b2, ww2, empty_stream(1), shards=2)
            case(f"{btag}2 wal/s001 removed (shards 2)", b2, ww2, lambda d: shutil.rmtree(f"{d}/wal/s001"), shards=2)
            case(f"{btag}2 wal/s001 emptied, started --shards 1", b2, ww2, empty_stream(1), shards=1)
            case(f"{btag}2 wal/s001 removed, started --shards 1", b2, ww2, lambda d: shutil.rmtree(f"{d}/wal/s001"), shards=1)
            case(f"{btag}2 wal/s000 emptied (shards 2)", b2, ww2, empty_stream(0), shards=2)
        raise SystemExit
    print("== N1 cases (Rust-written, no checkpoint, same dir to both)")
    case("rs1 + empty wal/s001", rb1, w1, lambda d: os.mkdir(f"{d}/wal/s001"))
    case("rs1 + empty wal/s003", rb1, w1, lambda d: os.mkdir(f"{d}/wal/s003"))
    case("rs1 + wal/s001 with only spare.tmp (zeros)", rb1, w1,
         lambda d: (os.mkdir(f"{d}/wal/s001"), open(f"{d}/wal/s001/spare.tmp", "wb").write(b"\0" * 4096)))
    case("rs1 + empty s001 and s003", rb1, w1, lambda d: (os.mkdir(f"{d}/wal/s001"), os.mkdir(f"{d}/wal/s003")))
    case("rs2 + empty wal/s002 (shards 2)", rb2, w2, lambda d: os.mkdir(f"{d}/wal/s002"), shards=2)
    case("rs1 + s001 spare.tmp nonzero", rb1, w1,
         lambda d: (os.mkdir(f"{d}/wal/s001"), open(f"{d}/wal/s001/spare.tmp", "wb").write(b"\1" * 4096)))
    print("== log lost: stream of an existing shard missing or emptied")
    for tag, rb, cb, ww, cww in (("rs", rb1, cb1, w1, cw1),):
        pass
    for btag, b1, b2, ww1, ww2 in (("rs", rb1, rb2, w1, w2), ("cxx", cb1, cb2, cw1, cw2)):
        case(f"{btag}1 wal/s000 emptied (shards 1)", b1, ww1, empty_stream(0))
        case(f"{btag}1 wal/s000 removed (shards 1)", b1, ww1, lambda d: shutil.rmtree(f"{d}/wal/s000"))
        case(f"{btag}2 wal/s001 emptied (shards 2)", b2, ww2, empty_stream(1), shards=2)
        case(f"{btag}2 wal/s001 removed (shards 2)", b2, ww2, lambda d: shutil.rmtree(f"{d}/wal/s001"), shards=2)
        case(f"{btag}2 wal/s000 emptied (shards 2)", b2, ww2, empty_stream(0), shards=2)
        case(f"{btag}2 wal/s001 emptied, started --shards 1", b2, ww2, empty_stream(1), shards=1)
        case(f"{btag}2 wal/s001 removed, started --shards 1", b2, ww2, lambda d: shutil.rmtree(f"{d}/wal/s001"), shards=1)
        case(f"{btag}2 intact, started --shards 1", b2, ww2, lambda d: None, shards=1)
    print("== README lines")
    case("new dir with only empty wal/s000", None, {}, lambda d: os.makedirs(f"{d}/wal/s000"))
    case("new dir with only a damaged io_fence", None, {}, lambda d: (os.makedirs(d), open(f"{d}/io_fence", "wb").write(b"junk")))
    def dmg_fence(src):
        def f(d):
            os.makedirs(d)
            data = bytearray(open(f"{src}/io_fence", "rb").read()); data[3] ^= 0xff
            open(f"{d}/io_fence", "wb").write(bytes(data))
        return f
    case("new dir with only a bit-flipped real io_fence (rs)", None, {}, dmg_fence(rb1))
    case("new dir with only a bit-flipped real io_fence (cxx)", None, {}, dmg_fence(cb1))
    case("rs1 no io_fence + wal/x", rb1, w1, lambda d: (os.unlink(f"{d}/io_fence"), os.mkdir(f"{d}/wal/x")))
    case("cxx1 no io_fence + wal/x", cb1, cw1, lambda d: (os.unlink(f"{d}/io_fence"), os.mkdir(f"{d}/wal/x")))
    case("rs1 no io_fence + wal/s001 (empty)", rb1, w1, lambda d: (os.unlink(f"{d}/io_fence"), os.mkdir(f"{d}/wal/s001")))
    case("rs1 no io_fence + wal/s256", rb1, w1, lambda d: (os.unlink(f"{d}/io_fence"), os.mkdir(f"{d}/wal/s256")))
    case("rs1 no io_fence + file wal/x", rb1, w1, lambda d: (os.unlink(f"{d}/io_fence"), open(f"{d}/wal/x", "w").close()))
    print("== checkpoint dir + extra empty stream (README: Rust starts, C++ refuses)")
    has_ckpt = [b for b in (cb1, cb2) if os.path.isdir(f"{b}/ckpt")]
    print("C++ bases with ckpt/:", has_ckpt, flush=True)
    case("cxx1 + empty wal/s001", cb1, cw1, lambda d: os.mkdir(f"{d}/wal/s001"))
finally:
    json.dump(results, open(f"{WORK}/results.json", "w"), indent=1)
    auth.stop()
