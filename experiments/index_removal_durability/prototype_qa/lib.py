import os, shutil, signal, socket, struct, subprocess, sys, tempfile, time, select
EXEC, CREATE, DELETE, INDEX = 1, 2, 3, 6
TYPE, EMAIL_INDEX = 256, 1

def sh(*cmd):
    return subprocess.run(cmd, check=True, capture_output=True, text=True).stdout.strip()

def frame(kind, op, req_id, target=b"\0"*16, body=b"", ev=0):
    return struct.pack("<IBBHIIQ16sQ", 48+len(body), kind, 0, 0, op, 0, req_id, target, ev) + body

def create_f(rid, email, bal=0):
    return frame(CREATE, TYPE, rid, body=struct.pack("<qQBB6x64s96s", bal, 1, len(email), 1, email, b"n"))
def setemail_f(rid, oid, email):
    return frame(EXEC, 1005, rid, oid, struct.pack("<QB64s7x", 1, len(email), email))
def deposit_f(rid, oid, amt=1):
    return frame(EXEC, 1003, rid, oid, struct.pack("<qQ", amt, 1))
def delete_f(rid, oid):
    return frame(DELETE, 0, rid, oid)
def lookup_f(rid, email, maxr=4096):
    return frame(INDEX, EMAIL_INDEX, rid, body=struct.pack("<II", maxr, 0) + email)

class Conn:
    def __init__(self, port):
        self.s = socket.create_connection(("127.0.0.1", port), 5)
        self.buf = b""
    def send(self, f): self.s.sendall(f)
    def recv(self, timeout):
        end = time.time()+timeout
        while len(self.buf) < 4 or len(self.buf) < struct.unpack_from("<I", self.buf)[0]:
            left = end-time.time()
            if left <= 0: return None
            r,_,_ = select.select([self.s],[],[],left)
            if not r: continue
            d = self.s.recv(1<<20)
            if not d: return "EOF"
            self.buf += d
        n = struct.unpack_from("<I", self.buf)[0]
        b, self.buf = self.buf[:n], self.buf[n:]
        _, _, flags, st = struct.unpack_from("<IBBH", b)
        rid = struct.unpack_from("<Q", b, 16)[0]
        return {"status": st, "durable": bool(flags & 1), "id": b[24:40], "body": b[48:n], "rid": rid}
    def call(self, f, timeout=10):
        self.send(f); return self.recv(timeout)

def ids(r):
    if r is None or r == "EOF": return r
    return sorted(r["body"][i:i+16].hex() for i in range(0, len(r["body"]), 16))

def start(binary, data, port, log, shards, extra=()):
    p = subprocess.Popen([binary, "--shards", str(shards), "--objects", "8192", "--port", str(port), "--data-dir", data, *extra],
                         stdout=log, stderr=log)
    end = time.time()+30
    while time.time() < end and p.poll() is None:
        try:
            socket.create_connection(("127.0.0.1", port), 1).close(); return p
        except OSError: time.sleep(0.05)
    p.kill(); raise RuntimeError("server did not start")

def mount(img, mnt):
    loop = sh("losetup", "--find", "--show", img)
    os.makedirs(mnt, exist_ok=True)
    sh("mount", "-o", "noatime", loop, mnt)
    return loop

def umount(mnt, loop):
    for _ in range(100):
        if subprocess.run(["umount", mnt], capture_output=True).returncode == 0: break
        time.sleep(0.1)
    else: raise RuntimeError("cannot unmount")
    subprocess.run(["losetup", "-d", loop], capture_output=True)
