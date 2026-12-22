"""Duet probe for AFR-R-01/AFR-D-02 on main: acknowledged deposits, SIGKILL, damage the newest WAL segment in the
middle, restart, count what is served. Usage: walloss.py BUILD MODE  (MODE: none | flip | zero_block | flip_last)"""
import glob, os, signal, shutil, struct, subprocess, sys, tempfile, time
sys.path.insert(0, "/home/user/w490/tests")
import test_async_failover as af
import test_fail_closed as fc
import witness_state
from ports import free_ports
BUILD, MODE = sys.argv[1], sys.argv[2]
N, HIT = int(os.environ.get("N", 20)), int(os.environ.get("HIT", 10))

def crc32c(data):
    crc = 0xFFFFFFFF
    for byte in data:
        crc ^= byte
        for _ in range(8):
            crc = (crc >> 1) ^ (0x82F63B78 if crc & 1 else 0)
    return crc ^ 0xFFFFFFFF

def records(d):
    out = []
    for seg in sorted(glob.glob(f"{d}/wal/s000/*.wal")):
        b = open(seg, "rb").read(); off = 4096
        while off + 56 <= len(b):
            crc, total, lsn, t, flags = struct.unpack_from("<IIQHH", b, off)
            if total < 56 or total > len(b) - off:
                if any(b[off:(off // 4096 + 1) * 4096]): break
                off = (off // 4096 + 1) * 4096; continue
            if crc32c(b[off + 4:off + total]) != crc: break
            if t != 6: out.append((seg, off, lsn, total))
            off += total
    return out

work = tempfile.mkdtemp(prefix="duet-d02-")
auth = witness_state.Authority(BUILD, work)
cli, adm = free_ports(2)
d = f"{work}/d"
args = [f"{BUILD}/snc_server", "--shards", "1", "--objects", "4096", "--port", str(cli), "--admin-port", str(adm),
        "--data-dir", d, "--checkpoint-s", "3600"] + auth.args
try:
    p = af.Proc(args); assert af.wait_port(cli), p.text()
    oid = fc.create_here(cli)
    acked = sum(1 for _ in range(N) if fc.deposit(cli, oid, 1) == fc.OK)
    _, bal_before = fc.balance(cli, oid)
    p.signal(signal.SIGKILL); p.p.wait(timeout=30)
    recs = records(d)
    seg = recs[-1][0]
    # the record of deposit HIT (records after the create, in LSN order)
    tail = [r for r in recs if r[0] == seg]
    tgt = tail[-(N - HIT + 1)] if MODE != "flip_last" else tail[-1]
    b = bytearray(open(seg, "rb").read())
    if MODE in ("flip", "flip_last"):
        b[tgt[1] + 60] ^= 0x01
    elif MODE == "zero_block":
        s = tgt[1] // 4096 * 4096; b[s:s + 4096] = bytes(4096)
    open(seg, "wb").write(bytes(b))
    p2 = af.Proc(args)
    up = af.wait_port(cli, timeout=15) if "timeout" in af.wait_port.__code__.co_varnames else af.wait_port(cli)
    time.sleep(0.5)
    rc = p2.p.poll()
    st, bal = fc.balance(cli, oid) if rc is None else (None, None)
    lost = (bal_before - bal) if bal is not None else None
    said = p2.lines[:12]
    print(f"{MODE}: acked {acked} deposits, balance before kill {bal_before}; restart "
          f"{'running' if rc is None else f'exited {rc}'}; balance after {bal}; acknowledged deposits missing {lost}; "
          f"node said {said}")
    print("ADMIN STATUS:", af.ask(adm, "STATUS", 3)); print("LINES:", p2.lines)
    p2.stop()
finally:
    auth.stop(); shutil.rmtree(work, ignore_errors=True)
