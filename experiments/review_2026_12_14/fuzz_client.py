# Random/structured frame fuzzer against the client port; checks liveness.
import sys, struct, random, socket, time; sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from snclib import *
seed = int(sys.argv[1]) if len(sys.argv) > 1 else 1
N = int(sys.argv[2]) if len(sys.argv) > 2 else 3000
shards = int(sys.argv[3]) if len(sys.argv) > 3 else 2
rnd = random.Random(seed)
srv = Server(shards=shards, tag=f"fz{seed}")
ids = []
for i in range(20):
    r = req(srv.port, hdr(CREATE, ACCOUNT, account_args(b"e%d" % (i % 3))))
    if r["status"] == 0: ids.append(r["id"])
OPS = [0, 1, 2, 3, 1001, 1002, 1003, 1004, 1005, 1006, 1007, 1008, 1009, 1010, 1011, 1012, 1020, 65535, 65536, 0xffffffff]
def rtarget():
    c = rnd.random()
    if c < 0.5 and ids: return rnd.choice(ids)
    if c < 0.6: return b"\0" * 16
    return bytes(rnd.randrange(256) for _ in range(16))
def rargs():
    c = rnd.random()
    if c < 0.2: return b""
    if c < 0.5: return struct.pack("<qQ", rnd.choice([1, -1, 0, 2**63-1, -2**63]), rnd.randrange(2**64))
    if c < 0.7: return rtarget() + struct.pack("<qQ", rnd.choice([1, 2**62, -5]), 1)
    if c < 0.8: return account_args(b"z" * rnd.randrange(0, 70))[:rnd.choice([182, 184, 100])] if False else account_args(b"q")
    return bytes(rnd.randrange(256) for _ in range(rnd.choice([1, 7, 15, 16, 17, 300, 5000, 65536-48, 65536])))
def frame():
    kind = rnd.choice([1, 1, 1, 2, 2, 3, 4, 5, 6, 6, 0, 7, 16, 255])
    flags = rnd.choice([0, 0, 1, 2, 4, 4, 5, 6, 7, 255])
    if kind == 6:
        op = rnd.choice([1, 0, 2, 0x80000001, 0x80000002, 0xffffffff])
        args = struct.pack("<II", rnd.choice([0, 1, 4096, 4097, 2**32-1]), rnd.choice([0, 0, 1])) + bytes(rnd.randrange(256) for _ in range(rnd.choice([0, 1, 8, 256, 257, 4000])))
        if rnd.random() < 0.2: args = args[:rnd.randrange(8)]
    elif kind == 2:
        op = rnd.choice([ACCOUNT, 0, 1, 2, 3, 255, 257, 2**32-1])
        args = account_args(b"f") if rnd.random() < 0.5 else rargs()
    else:
        op = rnd.choice(OPS); args = rargs()
    if flags & 4 and rnd.random() < 0.7:
        args = struct.pack("<QQ", rnd.choice([0, 1, 2, rnd.randrange(2**64)]), rnd.choice([0, 1, 2**64-1, rnd.randrange(100)])) + args
    args = args[:65536]
    target = rtarget()
    if kind == 2 and rnd.random() < 0.6: target = b"\0" * 16
    return hdr(kind, op, args, req_id=rnd.randrange(2**64), target=target, flags=flags, ev=rnd.choice([0, 0, 1, 2**64-1]))
bad = 0
t0 = time.time()
for i in range(N):
    try:
        s = socket.create_connection(("127.0.0.1", srv.port + rnd.randrange(shards)), 3)
        s.settimeout(3)
        k = rnd.randrange(1, 8)
        fs = [frame() for _ in range(k)]
        blob = b"".join(fs)
        mode = rnd.random()
        if mode < 0.05: blob = blob[:rnd.randrange(len(blob))]          # truncated
        elif mode < 0.1: blob += bytes(rnd.randrange(256) for _ in range(rnd.randrange(1, 200)))  # trailing garbage
        elif mode < 0.13: blob = struct.pack("<I", rnd.choice([0, 1, 47, 48+65536+1, 2**32-1])) + blob[4:]
        s.sendall(blob)
        if rnd.random() < 0.1: s.shutdown(socket.SHUT_WR)
        buf = b""
        if rnd.random() < 0.7:
            try:
                end = time.time() + 0.5
                while time.time() < end:
                    c = s.recv(1 << 20)
                    if not c: break
                    buf += c
                    # count responses
                    n = 0; p = 0
                    while len(buf) - p >= 48 and len(buf) - p >= struct.unpack_from("<I", buf, p)[0]:
                        p += struct.unpack_from("<I", buf, p)[0]; n += 1
                    if n >= k: break
            except socket.timeout: pass
        s.close()
    except OSError as e:
        pass
    if i % 200 == 199:
        if not srv.alive():
            print("DEAD at", i); print(srv.text()[-3000:]); bad = 1; break
print("seed", seed, "iters", i + 1, "secs", round(time.time() - t0, 1), "alive", srv.alive(), "rss_kb", srv.rss_kb() if srv.p.poll() is None else None)
log = srv.text()
print("log tail:", log[-1500:])
srv.stop()
