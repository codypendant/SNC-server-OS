#!/usr/bin/env python3
"""U-7 crash reproduction over the wire, for snc_server (C++) or snc_rs_server (Rust). Needs root.

The data directory sits on ext4 on a loop device. After one account is created with balance 100 and
acknowledged, the filesystem is frozen (fsfreeze flushes everything first, then blocks every write), and
the backing image is copied: that copy is the disk a power loss at this instant would leave. Then, each on
its own connection:

  W   withdraw 100, DURABLE      applied in memory; its WAL write blocks, so it cannot be acknowledged
  P1  withdraw 50                insufficient funds only because of W
  P2  deposit 1, expected v1     version conflict only because of W
  P3  get_balance (default)      control: a default read waits for durability
  P4  get_balance allow_undurable  control: shows W is applied but not durable

The server is killed, the copy is mounted and served, and the account is read. A probe answered before
the kill whose answer the recovered state does not explain is a U-7 violation.

Usage: repro.py cxx PATH/snc_server | rust PATH/snc_rs_server
Exit 0 = ran (verdict printed), 2 = could not run.
"""
import os
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import time

EXEC, CREATE, RESP = 1, 2, 16
ALLOW_UNDURABLE = 1
TYPE, GET_BALANCE, DEPOSIT, WITHDRAW = 256, 1006, 1003, 1004
STATUS = {0: "OK", 1: "E_NOT_FOUND", 5: "E_VERSION_CONFLICT", 6: "E_APP"}
APP = {1: "INSUFFICIENT_FUNDS"}
WAIT_S = 2.0


def sh(*cmd):
    return subprocess.run(cmd, check=True, capture_output=True, text=True).stdout.strip()


def req(kind, flags, op, req_id, target=b"\0" * 16, expected=0, body=b""):
    return struct.pack("<IBBHIIQ", 48 + len(body), kind, flags, 0, op, 0, req_id) + target + \
        struct.pack("<Q", expected) + body


def recv(s, timeout):
    s.settimeout(timeout)
    buf = b""
    try:
        while len(buf) < 4 or len(buf) < struct.unpack_from("<I", buf)[0]:
            data = s.recv(1 << 16)
            if not data:
                return None
            buf += data
    except socket.timeout:
        return None
    _, _, flags, st, app = struct.unpack_from("<IBBHH", buf)
    return {"status": STATUS.get(st, st), "app": APP.get(app, app), "durable": bool(flags & 1),
            "id": buf[24:40], "version": struct.unpack_from("<Q", buf, 40)[0], "body": buf[48:]}


def show(r, waited=WAIT_S):
    if r is None:
        return f"no answer within {waited} s (withheld)"
    s = f"{r['status']}"
    if r["status"] == "E_APP":
        s += f" app={r['app']}"
    s += f" version={r['version']} durable={int(r['durable'])}"
    if r["status"] == "OK" and len(r["body"]) >= 8:
        s += f" balance={struct.unpack_from('<q', r['body'])[0]}"
    return s


def amount(n):
    return struct.pack("<qQ", n, 1)


def start(engine, binary, data, port, log):
    if engine == "cxx":
        cmd = [binary, "--shards", "1", "--objects", "4096", "--port", str(port), "--data-dir", data]
    else:
        cmd = [binary, "--port", str(port), "--data-dir", data]
    p = subprocess.Popen(cmd, stdout=log, stderr=log)
    end = time.time() + 30
    while time.time() < end and p.poll() is None:
        try:
            return p, socket.create_connection(("127.0.0.1", port), 1)
        except OSError:
            time.sleep(0.05)
    p.kill()
    raise RuntimeError("server did not start")


def mount(img, mnt):
    loop = sh("losetup", "--find", "--show", img)
    os.makedirs(mnt, exist_ok=True)
    sh("mount", "-o", "noatime", loop, mnt)
    return loop


def umount(mnt, loop):
    # A killed io_uring user releases its files asynchronously, so the first umount can find them busy.
    for _ in range(100):
        if subprocess.run(["umount", mnt], capture_output=True).returncode == 0:
            break
        time.sleep(0.1)
    else:
        raise RuntimeError(f"cannot unmount {mnt}")
    subprocess.run(["losetup", "-d", loop], capture_output=True)


def main():
    if len(sys.argv) != 3 or sys.argv[1] not in ("cxx", "rust"):
        print(__doc__, file=sys.stderr)
        return 2
    engine, binary = sys.argv[1], os.path.abspath(sys.argv[2])
    work = tempfile.mkdtemp(prefix="snc-u7-")
    img, snap, mnt = f"{work}/disk.img", f"{work}/snap.img", f"{work}/mnt"
    log = open(f"{work}/server.log", "w")
    port = 24000 + os.getpid() % 4000
    sh("truncate", "-s", "256M", img)
    sh("mkfs.ext4", "-q", img)
    loop = mount(img, mnt)
    proc = None
    frozen = False
    try:
        proc, c0 = start(engine, binary, f"{mnt}/data", port, log)
        create = struct.pack("<qQBB6x64s96s", 100, 1, 1, 1, b"e", b"n")
        c0.sendall(req(CREATE, 0, TYPE, 1, body=create))
        r = recv(c0, 10)
        assert r and r["status"] == "OK" and r["durable"], f"create: {r}"
        acct = r["id"]
        print(f"engine {engine}: account created, balance 100, version 1, acknowledged durable")

        conns = [socket.create_connection(("127.0.0.1", port), 5) for _ in range(5)]
        sh("fsfreeze", "-f", mnt)
        frozen = True
        shutil.copyfile(img, snap)
        print("filesystem frozen; power-loss image taken")

        w, p1, p2, p3, p4 = conns
        w.sendall(req(EXEC, 0, WITHDRAW, 2, acct, body=amount(100)))
        rw = recv(w, 0.5)
        print(f"W  withdraw 100 (DURABLE):           {show(rw, 0.5)}")
        p1.sendall(req(EXEC, 0, WITHDRAW, 3, acct, body=amount(50)))
        r1 = recv(p1, WAIT_S)
        print(f"P1 withdraw 50:                      {show(r1)}")
        p2.sendall(req(EXEC, 0, DEPOSIT, 4, acct, expected=1, body=amount(1)))
        r2 = recv(p2, WAIT_S)
        print(f"P2 deposit 1, expected_version 1:    {show(r2)}")
        p3.sendall(req(EXEC, 0, GET_BALANCE, 5, acct))
        r3 = recv(p3, WAIT_S)
        print(f"P3 get_balance (default):            {show(r3)}")
        p4.sendall(req(EXEC, ALLOW_UNDURABLE, GET_BALANCE, 6, acct))
        r4 = recv(p4, WAIT_S)
        print(f"P4 get_balance (allow_undurable):    {show(r4)}")

        proc.send_signal(signal.SIGKILL)
        sh("fsfreeze", "-u", mnt)
        frozen = False
        proc.wait(30)
        proc = None
        print("server killed (crash); serving the power-loss image")
    finally:
        if frozen:
            subprocess.run(["fsfreeze", "-u", mnt], capture_output=True)
        if proc:
            proc.kill()
            proc.wait()
        umount(mnt, loop)

    loop = mount(snap, mnt)
    try:
        proc, c = start(engine, binary, f"{mnt}/data", port + 1, log)
        c.sendall(req(EXEC, 0, GET_BALANCE, 7, acct))
        rr = recv(c, 10)
        proc.kill()
        proc.wait()
    finally:
        umount(mnt, loop)
    bal = struct.unpack_from("<q", rr["body"])[0]
    print(f"recovered: {show(rr)}")

    bad = []
    if r1 and r1["status"] == "E_APP" and bal >= 50:
        bad.append(f"P1 refused INSUFFICIENT_FUNDS, but the recovered balance is {bal} and W was never acknowledged")
    if r2 and r2["status"] == "E_VERSION_CONFLICT" and rr["version"] == 1:
        bad.append(f"P2 refused with version {r2['version']}, but the recovered version is 1")
    if r3 and r3["status"] == "OK":
        bad.append("control P3: a default read was answered from undurable state")
    if rw is not None:
        print("INCONCLUSIVE: W was acknowledged, so its write did not block on the frozen filesystem")
    elif bad:
        print("VERDICT: U-7 VIOLATION")
        for b in bad:
            print(f"  - {b}")
    else:
        print("VERDICT: no probe answered from state the crash lost")
    log.close()
    shutil.rmtree(work)
    return 0


if __name__ == "__main__":
    sys.exit(main())
