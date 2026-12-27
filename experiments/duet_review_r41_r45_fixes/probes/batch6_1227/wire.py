"""Probe helpers: a witness, either engine's server, and raw wire frames (include/snc/wire.h)."""
import os, socket, struct, subprocess, time

B = "/tmp/duet770/build"


def free_ports(n):
    # n consecutive free ports
    for base in range(23000, 60000, 17):
        ok = True
        for p in range(base, base + n):
            s = socket.socket()
            try:
                s.bind(("127.0.0.1", p))
            except OSError:
                ok = False
            finally:
                s.close()
            if not ok:
                break
        if ok:
            return base
    raise RuntimeError("no ports")


class Witness:
    def __init__(self, state):
        self.port = free_ports(1)
        self.p = subprocess.Popen([f"{B}/snc_witness", "--port", str(self.port), "--new-state", "1", "--state", state],
                                  stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        t = time.time()
        while True:
            r = subprocess.run([f"{B}/snc_ctl", "--control", f"127.0.0.1:{self.port}", "lease-authority"],
                               capture_output=True, text=True)
            if r.returncode == 0:
                self.id = r.stdout.strip()
                break
            assert time.time() - t < 20
            time.sleep(0.05)
        self.args = ["--leases", f"127.0.0.1:{self.port}", "--lease-authority", self.id]

    def stop(self):
        self.p.kill()
        self.p.wait()


class Server:
    def __init__(self, binary, shards, wit, data_dir=None, extra=(), expect_start=True):
        self.shards = shards
        self.port = free_ports(shards)
        args = [binary, "--shards", str(shards), "--port", str(self.port), *wit.args, *extra]
        if data_dir:
            args += ["--data-dir", data_dir]
        self.log = open(f"/tmp/duet770/out/probes/server_{os.path.basename(binary)}_{self.port}.log", "w+")
        self.p = subprocess.Popen(args, stdout=self.log, stderr=subprocess.STDOUT)
        self.conns = []
        if not expect_start:
            return
        t = time.time()
        for s in range(shards):
            while True:
                try:
                    c = socket.create_connection(("127.0.0.1", self.port + s))
                    c.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                    self.conns.append(c)
                    break
                except OSError:
                    if self.p.poll() is not None:
                        self.log.seek(0)
                        raise RuntimeError(f"{binary} exited {self.p.returncode}: {self.log.read()}")
                    assert time.time() - t < 20
                    time.sleep(0.05)
        self.req = 1

    def wait_exit(self, t=15):
        try:
            return self.p.wait(t)
        except subprocess.TimeoutExpired:
            return None

    def output(self):
        self.log.flush()
        self.log.seek(0)
        return self.log.read()

    def send(self, shard, kind, flags=0, op=0, target=(0, 0), ev=0, args=b"", raw_extra=None):
        f = struct.pack("<IBBHII Q QQ Q", 48 + len(args), kind, flags, 0, op, 0, self.req, target[0], target[1], ev)
        self.conns[shard].sendall(f + args)
        self.req += 1
        return self.req - 1

    def recv(self, shard):
        c = self.conns[shard]
        h = b""
        while len(h) < 48:
            d = c.recv(48 - len(h))
            if not d:
                raise EOFError
            h += d
        ln = struct.unpack_from("<I", h)[0]
        body = b""
        while len(body) < ln - 48:
            d = c.recv(ln - 48 - len(body))
            if not d:
                raise EOFError
            body += d
        (ln, kind, flags, status, app, owner, epoch, req, hi, lo, ver) = struct.unpack("<IBBHHHIQQQQ", h)
        return dict(kind=kind, flags=flags, status=status, app=app, owner=owner, epoch=epoch, req=req,
                    id=(hi, lo), version=ver, body=body)

    def call(self, shard, *a, **k):
        r = self.send(shard, *a, **k)
        x = self.recv(shard)
        assert x["req"] == r, (x, r)
        return x

    def stop(self, sig=9):
        for c in self.conns:
            c.close()
        if self.p.poll() is None:
            self.p.send_signal(sig)
        self.p.wait()


CREATE_LEN = 184
TYPE_ID, OP_GET, OP_DEPOSIT, OP_GET_BALANCE = 256, 1002, 1003, 1006


def create_args(balance=1, created=1, email=b"a@b", name=b"n"):
    a = bytearray(CREATE_LEN)
    struct.pack_into("<qQ", a, 0, balance, created)
    a[16] = len(email); a[17] = len(name)
    a[24:24 + len(email)] = email
    a[88:88 + len(name)] = name
    return bytes(a)


def amount_args(amount, now=1):
    return struct.pack("<qQ", amount, now)
