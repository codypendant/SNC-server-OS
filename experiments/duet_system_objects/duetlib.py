"""Client-port helpers for the system-object investigation (stdlib only).
Wire layout from include/snc/wire.h at the pinned commit."""
import os, socket, struct, subprocess, time, random, shutil, signal
BUILD = os.environ.get("SNC_BUILD", "build")
STATUS = {0: "OK", 1: "E_NOT_FOUND", 2: "E_TYPE_MISMATCH", 3: "E_UNKNOWN_OP", 4: "E_BAD_ARGS", 5: "E_VERSION_CONFLICT",
          9: "E_OVERLOADED", 11: "E_STANDBY", 12: "E_STALE", 13: "E_REPLAYED_OLD", 14: "E_NOT_OWNER",
          16: "E_MOVED", 17: "E_FENCED", 18: "E_MIGRATING"}
def sname(st): return STATUS.get(st, str(st))
REPLAYED = 4  # kRespReplayed
EXEC, CREATE, DELETE, TOPOLOGY, CLUSTER, INDEX = 1, 2, 3, 4, 5, 6
SEQ = 4
ACCOUNT, OP_DEPOSIT, OP_GET_BALANCE = 256, 1003, 1006

def hdr(kind, op=0, args=b"", req_id=1, target=b"\0"*16, flags=0, ev=0, length=None):
    L = 48 + len(args) if length is None else length
    return struct.pack("<IBBHIIQ16sQ", L, kind, flags, 0, op, 0, req_id, target, ev) + args

def recv_resp(s):
    buf = b""
    while len(buf) < 48 or len(buf) < struct.unpack_from("<I", buf, 0)[0]:
        c = s.recv(1 << 20)
        if not c:
            raise RuntimeError("closed")
        buf += c
    n = struct.unpack_from("<I", buf, 0)[0]
    _, kind, flags, status, app = struct.unpack_from("<IBBHH", buf, 0)
    ver, = struct.unpack_from("<Q", buf, 40)
    return dict(status=status, flags=flags, app=app, id=buf[24:40], version=ver, body=buf[48:n]), buf[n:]

def req(port, frame, timeout=5):
    with socket.create_connection(("127.0.0.1", port), timeout) as s:
        s.settimeout(timeout)
        s.sendall(frame)
        r, _ = recv_resp(s)
        return r

def account_args(email):
    return struct.pack("<qQBB6s64s96s", 1000, 1, len(email), 1, b"", email, b"n")

def free_port(span=1):
    rnd = random.Random(os.getpid() * 31 + time.time_ns())
    while True:
        b = rnd.randrange(40000, 60000 - span)
        try:
            ss = []
            for k in range(span):
                s = socket.socket(); ss.append(s); s.bind(("127.0.0.1", b + k))
            for s in ss: s.close()
            return b
        except OSError:
            for s in ss: s.close()

class Server:
    def __init__(self, shards=1, extra=(), tag=None):
        self.port = free_port(shards); self.adm = free_port()
        self.dir = f"/tmp/duet-sysobj-{tag or os.getpid()}-{self.port}"
        shutil.rmtree(self.dir, ignore_errors=True)
        self.log = open(self.dir + ".log", "w")
        self.args = [f"{BUILD}/snc_server", "--port", str(self.port), "--admin-port", str(self.adm),
                     "--data-dir", self.dir, "--shards", str(shards), "--objects", "20000"] + list(extra)
        self.start()
    def start(self):
        self.p = subprocess.Popen(self.args, stdout=self.log, stderr=subprocess.STDOUT)
        t = time.time()
        while time.time() - t < 20:
            if self.health(): return
            if self.p.poll() is not None: raise RuntimeError("died at start: " + self.text())
            time.sleep(0.05)
        raise RuntimeError("no start")
    def health(self):
        return admin(self.adm, "HEALTH", 1)
    def alive(self):
        if self.p.poll() is not None: return False
        try:
            r = req(self.port, hdr(TOPOLOGY), 3)
            return r["status"] == 0 and bool(self.health())
        except Exception:
            return False
    def text(self):
        self.log.flush()
        return open(self.dir + ".log").read()
    def crash(self):
        """SIGKILL: the next start recovers from the WAL (and checkpoint, if any)."""
        if self.p.poll() is None:
            self.p.send_signal(signal.SIGKILL)
        self.p.wait()
    def stop(self, keep=False):
        if self.p.poll() is None:
            self.p.terminate()
            try: self.p.wait(10)
            except subprocess.TimeoutExpired: self.p.kill(); self.p.wait()
        if not keep: shutil.rmtree(self.dir, ignore_errors=True)

def admin(port, line, timeout=3):
    try:
        with socket.create_connection(("127.0.0.1", port), timeout) as s:
            s.settimeout(timeout)
            s.sendall((line + "\n").encode())
            out = b""
            while not out.endswith(b"\n"):
                c = s.recv(65536)
                if not c: break
                out += c
            return out.decode(errors="replace").strip()
    except OSError:
        return None

def balance(port, acct):
    r = req(port, hdr(EXEC, OP_GET_BALANCE, target=acct))
    assert r["status"] == 0, r
    return struct.unpack("<qQ", r["body"])[0]

def seq_deposit(port, acct, client_id, seq, cents):
    body = struct.pack("<QQ", client_id, seq) + struct.pack("<qQ", cents, 1)
    return req(port, hdr(EXEC, OP_DEPOSIT, body, target=acct, flags=SEQ))

def index_ids(port, index_id, key):
    r = req(port, hdr(INDEX, index_id, struct.pack("<II", 16, 0) + key))
    return r["status"], [r["body"][i:i + 16] for i in range(0, len(r["body"]), 16)]

def verdict(name, expected, actual, ok):
    print(f"RESULT {name}: expected {expected}; actual {actual} -> {'AS EXPECTED' if ok else 'VIOLATION'}", flush=True)

def predicted_next_id(oid):
    """The ID minted right after oid by the same shard: same first 8 bytes,
    sequence (bytes 8..15, little-endian) plus one. Observed, not specified:
    on this commit one shard mints consecutive IDs from its lease block."""
    return oid[:8] + struct.pack("<Q", struct.unpack_from("<Q", oid, 8)[0] + 1)

def zero_account_args(email):
    return struct.pack("<qQBB6s64s96s", 0, 1, len(email), 1, b"", email, b"n")

def system_sweep(port, shards=2, span=64, client_base=0x5D0E7):
    """Find system objects (type < 256) WITHOUT the INDEX verb, the way PR
    #286's own test does: a sequenced create on each shard's port mints an ID
    right after that shard's last, then every ID within +-span of it that
    exists but is not an Account (EXEC get answers E_TYPE_MISMATCH) is a
    system object. Returns (ids found, the new account IDs). The sweep itself
    makes one new Session per shard; callers delete whatever it finds."""
    found, new_ids = [], []
    for sh in range(shards):
        body = struct.pack("<QQ", client_base + sh, 1) + zero_account_args(b"sweep")
        try:
            r = req(port + sh, hdr(CREATE, ACCOUNT, body, flags=SEQ))
        except OSError:
            continue
        if r["status"] != 0:
            continue
        new_ids.append(r["id"])
        hi, lo = struct.unpack("<QQ", r["id"])
        for q in range(max(1, lo - span), lo + span):
            t = struct.pack("<QQ", hi, q)
            if q != lo and t not in found and req(port + sh, hdr(EXEC, OP_GET_BALANCE, target=t))["status"] == 2:
                found.append(t)
    return found, new_ids
