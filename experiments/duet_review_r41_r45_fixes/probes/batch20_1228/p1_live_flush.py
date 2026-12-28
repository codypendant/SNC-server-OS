"""Duet probe p1: does a real C++ snc_server write one WAL flush larger than 2 MiB? Pipelined creates, then frames parsed."""
import glob, os, signal, socket, struct, subprocess, sys, tempfile, threading, time, shutil
sys.path.insert(0, sys.argv[2])
import witness_state, test_fail_closed as fc
from ports import free_ports
BUILD = sys.argv[1]; N = int(sys.argv[3]); CONNS = int(sys.argv[4]); GC = sys.argv[5]
work = tempfile.mkdtemp(prefix="duet827-p1-", dir="/tmp/duet827c/work")
auth = witness_state.Authority(BUILD, work)
d = f"{work}/d"
base, (admin,) = free_ports(8)[0], free_ports(1)
p = subprocess.Popen([f"{BUILD}/snc_server", "--shards", "1", "--port", str(base), "--admin-port", str(admin), "--data-dir", d,
                      "--checkpoint-s", "0", "--group-commit-us", GC, *auth.args], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
for line in p.stdout:
    if line.startswith("space uuid "): break
threading.Thread(target=p.stdout.read, daemon=True).start()
fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin")
args = struct.pack("<qQBB6s64s96s", 1000000, 1, 1, 1, b"", b"e", b"n")
req = struct.pack("<IBBHIIQ16sQ", 48 + len(args), 2, 0, 0, fc.ACCOUNT, 0, 1, b"\0" * 16, 0) + args
oks = [0] * CONNS
def one(i):
    s = socket.create_connection(("127.0.0.1", base)); s.settimeout(60)
    s.sendall(req * N); buf = b""; got = 0; ok = 0
    while got < N:
        c = s.recv(1 << 20)
        if not c: break
        buf += c
        while len(buf) >= 48 and len(buf) >= struct.unpack_from("<I", buf)[0]:
            L, _, _, st = struct.unpack_from("<IBBH", buf); buf = buf[L:]; got += 1; ok += st == 0
    oks[i] = ok
ts = [threading.Thread(target=one, args=(i,)) for i in range(CONNS)]
[t.start() for t in ts]; [t.join() for t in ts]
print("acknowledged OK:", sum(oks), "of", N * CONNS)
p.send_signal(signal.SIGKILL); p.wait()
FRAME = 72
def frames(buf):
    out = []
    for at in range(4096, len(buf) - FRAME, 8):
        b = buf[at:at + FRAME]
        if struct.unpack_from("<I", b, 4)[0] == FRAME and struct.unpack_from("<H", b, 16)[0] == 6 and struct.unpack_from("<I", b, 52)[0] == 16:
            out.append((at, struct.unpack_from("<Q", b, 8)[0], struct.unpack_from("<Q", b, 56)[0]))
    return out
sizes = []
for f in sorted(glob.glob(f"{d}/wal/s000/*.wal")):
    buf = open(f, "rb").read()
    fr = frames(buf)
    opens = {}
    for at, a, z in fr:
        opens.setdefault((a, z), []).append(at)
    for (a, z), ats in opens.items():
        if len(ats) == 2: sizes.append((ats[1] + FRAME - ats[0], a, z, os.path.basename(f)))
sizes.sort(reverse=True)
print("flushes:", len(sizes), "largest (bytes, first, last):", sizes[:5])
print("flushes > 2 MiB:", sum(s[0] > (2 << 20) for s in sizes))
if len(sys.argv) > 6: shutil.copytree(d, sys.argv[6]); print("kept", sys.argv[6])
auth.stop(); shutil.rmtree(work)
