#!/usr/bin/env python3
"""Duet 834 probe p8: the history file under attack, real servers. Each case: start, stop (SIGTERM), change `history`,
start again; report whether the start served (HEALTH) or refused, what it said about history, the ID before/after and
the file bytes. Rust (snc_rs_server at the PR head) and C++ (snc_server) side by side, 2 shards.
Usage: p8_history.py BUILD RUST_SERVER TESTS_DIR"""
import os, shutil, signal, subprocess, sys, tempfile, time

BUILD, RUST, TESTS = sys.argv[1:4]
sys.path.insert(0, TESTS)
import witness_state, test_fail_closed as fc  # noqa: E402
from ports import free_ports  # noqa: E402

work = tempfile.mkdtemp(prefix="p8-", dir="/tmp/duet834/work")
auth = witness_state.Authority(BUILD, work)


def start(binary, d):
    base, (admin,) = free_ports(8)[0], free_ports(1)
    log = open(f"{d}.log", "w")
    p = subprocess.Popen([binary, "--shards", "2", "--port", str(base), "--admin-port", str(admin), "--data-dir", d,
                          "--checkpoint-s", "0", *auth.args] if "rs" not in os.path.basename(binary) else
                         [binary, "--shards", "2", "--port", str(base), "--admin-port", str(admin), "--data-dir", d, *auth.args],
                         stdout=log, stderr=subprocess.STDOUT)
    served = False
    for _ in range(100):
        if p.poll() is not None:
            break
        try:
            if fc.ask(admin, "HEALTH", 1):
                served = True
                break
        except Exception:
            pass
        time.sleep(0.1)
    if p.poll() is None:
        p.send_signal(signal.SIGTERM)
        p.wait()
    log.close()
    said = [l.strip() for l in open(f"{d}.log") if "history" in l.lower() or "refus" in l.lower()]
    return served, said


def hist(d):
    try:
        b = open(f"{d}/history", "rb").read()
    except FileNotFoundError:
        return None
    except IsADirectoryError:
        return "a directory"
    return b[8:24].hex()[:8], len(b), [int.from_bytes(b[32 + 8 * i:40 + 8 * i], "little") for i in range((len(b) - 36) // 8)]


def case(name, binary, change):
    d = f"{work}/{name}-{os.path.basename(binary)}"
    start(binary, d)
    before = hist(d)
    other = f"{work}/other-{os.path.basename(binary)}"
    change(d, other, binary)
    served, said = start(binary, d)
    after = hist(d)
    print(f"{os.path.basename(binary):14} {name:28} served={served} before={before} after={after} said={said[-2:]}")


def delete(d, o, b): os.remove(f"{d}/history")
def truncate1(d, o, b): open(f"{d}/history", "r+b").truncate(os.path.getsize(f"{d}/history") - 1)
def truncate0(d, o, b): open(f"{d}/history", "wb").close()
def flip(d, o, b):
    x = bytearray(open(f"{d}/history", "rb").read()); x[10] ^= 1; open(f"{d}/history", "wb").write(x)
def flip_reserved(d, o, b):  # bytes 28..32 are reserved; set one and fix the CRC: a later format?
    import binascii
    x = bytearray(open(f"{d}/history", "rb").read()); x[29] = 7
    sys.path.insert(0, "/tmp/duet834/rev/experiments/duet_review_r41_r45_fixes/probes/batch20_1228")
    os.environ.setdefault("DUET_CRC_LIB", "/tmp/duet834/bin/libcrc32c.so")
    import rulec_check as rc
    x[-4:] = rc.crc(bytes(x[:-4])).to_bytes(4, "little"); open(f"{d}/history", "wb").write(x)
def directory(d, o, b):
    os.remove(f"{d}/history"); os.mkdir(f"{d}/history")
def foreign(d, o, b):  # another node's history file copied in
    if not os.path.exists(o): start(b, o)
    shutil.copy(f"{o}/history", f"{d}/history")
def stale_after_delete(d, o, b):  # keep a copy, lose the file once (new ID), then put the old copy back
    shutil.copy(f"{d}/history", f"{d}.old"); os.remove(f"{d}/history"); start(b, d); shutil.copy(f"{d}.old", f"{d}/history")


try:
  for binary in (RUST, f"{BUILD}/snc_server"):
   for name, ch in [("delete", delete), ("truncate by 1", truncate1), ("truncate to 0", truncate0), ("flip ID byte", flip),
                     ("reserved byte set, CRC fixed", flip_reserved), ("history is a directory", directory),
                     ("another node's file", foreign), ("stale copy put back", stale_after_delete)]:
        case(name.replace(" ", "_").replace(",", ""), binary, ch)
finally:
  auth.stop()
shutil.rmtree(work)
