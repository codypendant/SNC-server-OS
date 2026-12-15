import os, random, shutil, socket, struct, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tests"))
import witness_state  # noqa: E402

BUILD = os.environ.get("SNC_BUILD", os.path.join(HERE, "..", "..", "build"))
EXEC, CREATE, DELETE, TOPOLOGY, CLUSTER, INDEX = 1, 2, 3, 4, 5, 6
APPLIED, SEQ = 2, 4
ACCOUNT, DEPOSIT, GET_BALANCE = 256, 1003, 1006
EMAIL_INDEX = 1


def frame(kind, op=0, args=b"", req_id=1, target=b"\0" * 16, flags=0):
    return struct.pack("<IBBHIIQ16sQ", 48 + len(args), kind, flags, 0, op, 0, req_id, target, 0) + args


def account(email):
    return struct.pack("<qQBB6s64s96s", 1000, 1, len(email), 1, b"", email, b"n")


def read_resp(s):
    buf = b""
    while len(buf) < 48 or len(buf) < struct.unpack_from("<I", buf)[0]:
        c = s.recv(1 << 16)
        if not c:
            raise EOFError("closed")
        buf += c
    n, _, flags, status = struct.unpack_from("<IBBH", buf)
    return dict(status=status, flags=flags, id=buf[24:40], body=buf[48:n])


def call(port, f, timeout=5):
    with socket.create_connection(("127.0.0.1", port), timeout) as s:
        s.settimeout(timeout)
        s.sendall(f)
        return read_resp(s)


def balance(port, oid):
    r = call(port, frame(EXEC, GET_BALANCE, target=oid))
    return struct.unpack_from("<q", r["body"])[0] if r["status"] == 0 else None


def index_count(port, key):
    r = call(port, frame(INDEX, EMAIL_INDEX, struct.pack("<II", 4096, 0) + key))
    return len(r["body"]) // 16


def admin(port, line, timeout=3):
    try:
        with socket.create_connection(("127.0.0.1", port), timeout) as s:
            s.settimeout(timeout)
            s.sendall((line + "\n").encode())
            out = b""
            while not out.endswith(b"\n"):
                c = s.recv(65536)
                if not c:
                    break
                out += c
            return out.decode(errors="replace").strip()
    except OSError:
        return None


def free_ports(n):
    while True:
        b = random.randrange(20000, 60000 - n)
        ss = []
        try:
            for k in range(n):
                s = socket.socket()
                ss.append(s)
                s.bind(("127.0.0.1", b + k))
            return list(range(b, b + n))
        except OSError:
            pass
        finally:
            for s in ss:
                s.close()


def work_dir(tag):
    d = f"/tmp/snc-r41-{tag}-{os.getpid()}"
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    return d


class Proc:
    def __init__(self, args, log, adm=None, wait=True):
        self.args, self.log, self.adm = args, log, adm
        self.start(wait)

    def start(self, wait=True):
        self.p = subprocess.Popen(self.args, stdout=open(self.log, "a"), stderr=subprocess.STDOUT)
        if wait and self.adm:
            end = time.time() + 20
            while not admin(self.adm, "HEALTH", 1):
                if self.p.poll() is not None or time.time() > end:
                    raise RuntimeError("did not start: " + self.tail())
                time.sleep(0.05)

    def exit_code(self, timeout=20):
        try:
            return self.p.wait(timeout)
        except subprocess.TimeoutExpired:
            return None

    def stop(self):
        if self.p.poll() is None:
            self.p.terminate()
            try:
                self.p.wait(10)
            except subprocess.TimeoutExpired:
                self.p.kill()
                self.p.wait()

    def tail(self, n=600):
        return open(self.log).read()[-n:]

    def rss_mb(self):
        for line in open(f"/proc/{self.p.pid}/status"):
            if line.startswith("VmRSS:"):
                return int(line.split()[1]) // 1024


def server(d, name, port, adm, extra=()):
    return Proc([f"{BUILD}/snc_server", "--port", str(port), "--admin-port", str(adm), "--data-dir", f"{d}/{name}",
                 "--shards", "1", "--objects", "20000", *map(str, extra)], f"{d}/{name}.log", adm)


def authority(d, port):
    la = Proc(witness_state.lease_authority(BUILD, str(port), f"{d}/leases.state"), f"{d}/la.log")
    return la, witness_state.authority_id(BUILD, port)


def half_close(port, f, wait_s=0.0):
    s = socket.create_connection(("127.0.0.1", port), 5)
    s.settimeout(5)
    s.sendall(f)
    if wait_s:
        time.sleep(wait_s)
    s.shutdown(socket.SHUT_WR)
    try:
        return read_resp(s)["status"]
    except (EOFError, OSError):
        return None
    finally:
        s.close()
