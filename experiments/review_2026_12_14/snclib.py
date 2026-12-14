import os, socket, struct, subprocess, time, random, shutil
BUILD = os.environ.get("SNC_BUILD", "build")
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
        self.dir = f"/tmp/scratch-d-{tag or os.getpid()}-{self.port}"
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
    def stop(self, keep=False):
        if self.p.poll() is None:
            self.p.terminate()
            try: self.p.wait(10)
            except subprocess.TimeoutExpired: self.p.kill(); self.p.wait()
        if not keep: shutil.rmtree(self.dir, ignore_errors=True)
    def rss_kb(self):
        for l in open(f"/proc/{self.p.pid}/status"):
            if l.startswith("VmRSS:"): return int(l.split()[1])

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
