#!/usr/bin/env python3
"""Duet probe for PR 743: run real servers (C++ snc_server and Rust snc_rs_server) on damaged copies of
directories each engine made, and report whether each refuses or starts, and how many acknowledged objects
are still there.

Usage: damage.py CXX_BUILD RUST_BIN WORKDIR
"""
import os, shutil, socket, struct, subprocess, sys, time, glob

CXX, RUST, WORK = sys.argv[1], sys.argv[2], sys.argv[3]
os.makedirs(WORK, exist_ok=True)
CREATE, EXEC = 2, 1
TYPE_ID, OP_GET = 256, 1002


def free_port():
    s = socket.socket(); s.bind(("127.0.0.1", 0)); p = s.getsockname()[1]; s.close(); return p


def create_args(i):
    a = bytearray(184)
    struct.pack_into("<qQ", a, 0, 100 + i, i)
    return bytes(a)


class Conn:
    def __init__(self, port):
        self.s = socket.create_connection(("127.0.0.1", port), timeout=10); self.req = 1

    def call(self, kind, op, target=b"\0" * 16, args=b""):
        f = struct.pack("<IBBBBII", 48 + len(args), kind, 0, 0, 0, op, 0) + struct.pack("<Q", self.req) + target + struct.pack("<Q", 0) + args
        self.s.sendall(f); self.req += 1
        h = self._read(48)
        ln = struct.unpack_from("<I", h, 0)[0]
        body = self._read(ln - 48)
        return struct.unpack_from("<H", h, 6)[0], h[24:40], body

    def _read(self, n):
        b = b""
        while len(b) < n:
            c = self.s.recv(n - len(b))
            if not c: raise ConnectionError("closed")
            b += c
        return b


class Authority:
    def __init__(self):
        self.port = free_port()
        st = os.path.join(WORK, f"auth{self.port}")
        self.p = subprocess.Popen([f"{CXX}/snc_witness", "--port", str(self.port), "--new-state", "1", "--state", st],
                                  stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        end = time.time() + 20
        while True:
            r = subprocess.run([f"{CXX}/snc_ctl", "--control", f"127.0.0.1:{self.port}", "lease-authority"], capture_output=True, text=True)
            if r.returncode == 0: self.id = r.stdout.strip(); break
            if time.time() > end: raise RuntimeError("no authority")
            time.sleep(0.1)

    def stop(self): self.p.kill(); self.p.wait()


AUTH = None


def start(engine, d, wait=20):
    port = free_port()
    if engine == "cxx":
        args = [f"{CXX}/snc_server", "--shards", "1", "--port", str(port), "--leases", f"127.0.0.1:{AUTH.port}",
                "--lease-authority", AUTH.id, "--data-dir", d]
    else:
        args = [RUST, "--port", str(port), "--data-dir", d]
    log = open(os.path.join(WORK, "last_stderr.txt"), "wb")
    p = subprocess.Popen(args, stdout=log, stderr=subprocess.STDOUT)
    end = time.time() + wait
    while time.time() < end:
        if p.poll() is not None:
            log.close()
            return None, p.returncode, open(os.path.join(WORK, "last_stderr.txt"), errors="replace").read()[-600:]
        try:
            c = Conn(port)
            # C++ may accept before ready; try a GET of a zero id
            return (p, c), None, ""
        except OSError:
            time.sleep(0.05)
    p.kill(); p.wait()
    return None, "timeout", open(os.path.join(WORK, "last_stderr.txt"), errors="replace").read()[-600:]


def stop(h):
    p, c = h
    try: c.s.close()
    except Exception: pass
    p.kill(); p.wait()


def make(engine, d, runs, per_run):
    ids = []
    for r in range(runs):
        h, code, err = start(engine, d)
        assert h, f"{engine} make run {r}: {code} {err}"
        for i in range(per_run):
            for _ in range(200):
                try:
                    st, oid, _ = h[1].call(CREATE, TYPE_ID, args=create_args(len(ids)))
                except ConnectionError:
                    raise
                if st == 0: ids.append(oid); break
                time.sleep(0.05)
            else:
                raise RuntimeError(f"create failed status {st}")
        stop(h)
    return ids


def count(h, ids):
    n = 0
    for oid in ids:
        st, _, _ = h[1].call(EXEC, OP_GET, target=oid)
        n += st == 0
    return n


def stream(d): return os.path.join(d, "wal", "s000")


def segs(d): return sorted(glob.glob(os.path.join(stream(d), "*.wal")))


def trial(engine, base, ids, name, damage):
    d = os.path.join(WORK, f"{engine}_{name}")
    shutil.rmtree(d, ignore_errors=True)
    shutil.copytree(base, d, symlinks=True)
    note = damage(d)
    h, code, err = start(engine, d)
    if h is None:
        res = f"REFUSED (exit {code}): {err.strip().splitlines()[-1] if err.strip() else ''}"
    else:
        try:
            res = f"STARTED with {count(h, ids)} of {len(ids)} objects"
            time.sleep(0.5)
            if h[0].poll() is not None: res += f" then exited {h[0].returncode}"
        except (ConnectionError, OSError) as e:
            try: h[0].wait(timeout=10)
            except subprocess.TimeoutExpired: pass
            err = open(os.path.join(WORK, "last_stderr.txt"), errors="replace").read().strip()
            res = f"REFUSED after listening (exit {h[0].poll()}): {err.splitlines()[-1] if err else ''}"
        finally:
            stop(h)
    line = f"{engine:4} {name:28} {note or ''} -> {res}"
    print(line, flush=True)
    shutil.rmtree(d, ignore_errors=True)


def delete_newest(d): s = segs(d); os.remove(s[-1]); return f"[{len(s)} segs, deleted {os.path.basename(s[-1])}]"
def delete_two(d): s = segs(d); os.remove(s[-1]); os.remove(s[-2]); return f"[{len(s)} segs]"
def trunc(n):
    def f(d):
        s = segs(d); os.truncate(s[-1], n); return f"[{len(s)} segs, newest cut to {n}]"
    return f
def rename_bak(d): s = segs(d); os.rename(s[-1], s[-1] + ".bak"); return f"[{len(s)} segs]"
def move_top(d): s = segs(d); shutil.move(s[-1], os.path.join(d, os.path.basename(s[-1]))); return f"[{len(s)} segs]"
def spare_header(d):
    s = segs(d)
    with open(s[-1], "rb") as f: hdr = f.read(4096)
    with open(os.path.join(stream(d), "spare.tmp"), "wb") as f: f.write(hdr); f.truncate(os.path.getsize(s[-1]))
    return "[spare.tmp = newest's header block + zeros]"
def spare_full(d):
    s = segs(d); shutil.copy(s[-1], os.path.join(stream(d), "spare.tmp")); return "[spare.tmp = copy of newest segment]"
def _crc32c(b):
    t = []
    for i in range(256):
        c = i
        for _ in range(8): c = (c >> 1) ^ 0x82F63B78 if c & 1 else c >> 1
        t.append(c)
    c = 0xFFFFFFFF
    for x in b: c = t[(c ^ x) & 0xFF] ^ (c >> 8)
    return c ^ 0xFFFFFFFF
def _next_lsn(d):
    return NEXT[0]
def spare_next(tail):
    def f(d):
        s = segs(d)
        with open(s[-1], "rb") as fh: h = bytearray(fh.read(48))
        struct.pack_into("<Q", h, 24, _next_lsn(d)); struct.pack_into("<I", h, 12, 0)
        struct.pack_into("<I", h, 12, _crc32c(bytes(h)))
        with open(os.path.join(stream(d), "spare.tmp"), "wb") as fh:
            fh.write(bytes(h) + b"\0" * (4096 - 48)); fh.write(tail); fh.truncate(64 << 20)
        return f"[spare.tmp: valid header for next LSN {_next_lsn(d)}, then {len(tail)} bytes of 0xAB]"
    return f
NEXT = [0]
def intact(d): return f"[{len(segs(d))} segs]"


def main():
    global AUTH
    AUTH = Authority()
    try:
        for engine in sys.argv[4:] or ["rust", "cxx"]:
            for nseg, runs, per in (("3", 3, 400), ("1", 1, 400)):
                base = os.path.join(WORK, f"base_{engine}_{nseg}")
                shutil.rmtree(base, ignore_errors=True)
                ids = make(engine, base, runs, per)
                print(f"== {engine} base with {runs} run(s): files {sorted(os.listdir(base))}; stream {sorted(os.listdir(stream(base)))}", flush=True)
                cases = [("intact", intact), ("delete_newest", delete_newest), ("trunc0_newest", trunc(0)),
                         ("trunc4096_newest", trunc(4096)), ("rename_bak", rename_bak), ("move_top", move_top),
                         ("spare_header_only", spare_header), ("spare_full_copy", spare_full)]
                if nseg == "3": cases.append(("delete_two_newest", delete_two))
                NEXT[0] = len(ids) + 1
                cases += [("spare_next_hdr_zero", spare_next(b"")), ("spare_next_hdr_data", spare_next(b"\xab" * 4096))]
                only = os.environ.get("CASES")
                if only: cases = [c for c in cases if c[0] in only.split(",")]
                for name, dmg in cases:
                    trial(engine, base, ids, f"{nseg}seg_{name}", dmg)
                shutil.rmtree(base, ignore_errors=True)
    finally:
        AUTH.stop()


main()
