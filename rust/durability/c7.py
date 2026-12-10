#!/usr/bin/env python3
"""Spec C7 against snc_rs_server with real kernel errors (root, device-mapper).

A client pipelines deposits on 64 accounts while the WAL's device fails:
  eio     the device-mapper table is switched to the error target under load
  enospc   the filesystem is nearly full before the run
  rollover no inode is left, so the next WAL segment cannot be created
The server must stop with SIGABRT and the C7 message for that path. Then the device is restored, the server
restarted, and every account must hold its start balance plus between its acknowledged and its
sent deposits. Exit 0 iff both cases hold.

Usage: c7.py SERVER WORKDIR [CASE...]
"""
import os
import signal
import socket
import struct
import subprocess
import sys
import threading
import time

EXPECT = {"eio": "WAL write", "enospc": "WAL write", "rollover": "WAL segment rollover"}
DM, ACCOUNTS, WINDOW, START = "snc-c7", 64, 256, 1000
EXEC, CREATE, TYPE_ID, DEPOSIT, GET_BALANCE = 1, 2, 256, 1003, 1006


def sh(*cmd, check=True):
    r = subprocess.run(cmd, capture_output=True, text=True)
    if check and r.returncode:
        sys.exit(f"{' '.join(cmd)}: {r.stderr.strip() or r.stdout.strip()}")
    return r.stdout.strip()


def frame(kind, op, req_id, target=b"\0" * 16, args=b""):
    return struct.pack("<IBBHIIQ", 48 + len(args), kind, 0, 0, op, 0, req_id) + target + struct.pack("<Q", 0) + args


def replies(s):
    buf = b""
    while True:
        while len(buf) < 48 or len(buf) < struct.unpack_from("<I", buf)[0]:
            data = s.recv(1 << 16)
            if not data:
                return
            buf += data
        n, = struct.unpack_from("<I", buf)
        status, = struct.unpack_from("<H", buf, 6)
        req_id, = struct.unpack_from("<Q", buf, 16)
        yield status, req_id, buf[24:40], buf[48:n]
        buf = buf[n:]


def start(server, data, port, log):
    p = subprocess.Popen([server, "--port", str(port), "--data-dir", data], stderr=log)
    for _ in range(400):
        try:
            socket.create_connection(("127.0.0.1", port), 0.2).close()
            return p
        except OSError:
            if p.poll() is not None:
                sys.exit(f"server exited {p.returncode}")
            time.sleep(0.025)
    sys.exit("server did not start")


def load(port, fault):
    """Creates the accounts, then deposits 1 round robin until the server goes away."""
    s = socket.create_connection(("127.0.0.1", port))
    create = struct.pack("<qQBB6x", START, 0, 4, 1) + b"c7@x".ljust(64, b"\0") + b"n".ljust(96, b"\0")
    s.sendall(b"".join(frame(CREATE, TYPE_ID, i, args=create) for i in range(ACCOUNTS)))
    r = replies(s)
    ids = [next(r) for _ in range(ACCOUNTS)]
    assert all(st == 0 for st, *_ in ids), ids
    ids = [x[2] for x in sorted(ids, key=lambda x: x[1])]
    sent, acked, seq = [0] * ACCOUNTS, [0] * ACCOUNTS, 0
    fault.start()

    def send(n):
        nonlocal seq
        out = []
        for _ in range(n):
            sent[seq % ACCOUNTS] += 1
            out.append(frame(EXEC, DEPOSIT, seq, ids[seq % ACCOUNTS], struct.pack("<qQ", 1, 0)))
            seq += 1
        s.sendall(b"".join(out))
    end = time.time() + 120
    try:
        send(WINDOW)
        for st, req_id, _, _ in r:
            assert st == 0, st
            acked[req_id % ACCOUNTS] += 1
            if time.time() > end:
                break
            send(1)
    except OSError:
        pass
    return ids, sent, acked


def balances(port, ids):
    s = socket.create_connection(("127.0.0.1", port))
    s.sendall(b"".join(frame(EXEC, GET_BALANCE, i, x) for i, x in enumerate(ids)))
    out = [None] * len(ids)
    r = replies(s)
    for _ in ids:
        st, i, _, body = next(r)
        out[i] = struct.unpack_from("<q", body)[0] if st == 0 else None
    return out


def case(server, work, name):
    img, mnt = os.path.join(work, "c7.img"), os.path.join(work, "c7mnt")
    os.makedirs(mnt, exist_ok=True)
    with open(img, "wb") as f:
        f.truncate(256 << 20)
    loop = sh("losetup", "--find", "--show", img)
    linear = f"0 {sh('blockdev', '--getsz', loop)} linear {loop} 0"
    dev = loop
    if name == "eio":
        sh("dmsetup", "create", DM, "--table", linear)
        dev = f"/dev/mapper/{DM}"
    log = open(os.path.join(work, f"c7-{name}.log"), "w+")
    try:
        sh("mkfs.ext4", "-q", "-m", "0", "-N", "64", "-E", "nodiscard", dev)
        sh("mount", dev, mnt)
        filler = os.path.join(mnt, "filler")
        if name == "enospc":
            st = os.statvfs(mnt)
            sh("fallocate", "-l", str(st.f_bfree * st.f_frsize - (6 << 20)), filler)
        port = 20000 + os.getpid() % 10000
        proc = start(server, os.path.join(mnt, "data"), port, log)
        fill = os.path.join(mnt, "fill")
        if name == "rollover":
            os.mkdir(fill)
            try:
                for i in range(1 << 20):
                    open(os.path.join(fill, str(i)), "w").close()
            except OSError:
                pass

        def fail():
            if name == "eio":
                time.sleep(1)
                sh("dmsetup", "load", DM, "--table", f"0 {sh('blockdev', '--getsz', loop)} error")
                sh("dmsetup", "resume", DM)
        ids, sent, acked = load(port, threading.Thread(target=fail))
        try:
            proc.wait(30)
        except subprocess.TimeoutExpired:
            proc.kill()
        log.seek(0)
        text = log.read()
        stopped = proc.returncode == -signal.SIGABRT and f"{EXPECT[name]} failed" in text
        if name == "eio":
            if subprocess.run(["umount", mnt]).returncode:
                sh("umount", "-l", mnt, check=False)
            sh("dmsetup", "load", DM, "--table", linear)
            sh("dmsetup", "resume", DM)
            r = subprocess.run(["e2fsck", "-fy", dev], capture_output=True)
            if r.returncode > 1:
                sys.exit(f"e2fsck {r.returncode}")
            sh("mount", dev, mnt)
        elif name == "enospc":
            os.remove(filler)
        else:
            sh("rm", "-rf", fill)
        proc = start(server, os.path.join(mnt, "data"), port + 1, log)
        try:
            got = balances(port + 1, ids)
        finally:
            proc.terminate()
            proc.wait()
        bad = [(i, got[i], START + acked[i], START + sent[i]) for i in range(ACCOUNTS)
               if got[i] is None or not START + acked[i] <= got[i] <= START + sent[i]]
        print(f"{name}: {'abort' if stopped else 'NOT ABORTED'}, "
              f"acked {sum(acked)}, sent {sum(sent)}, recovered {sum(g or 0 for g in got) - START * ACCOUNTS}, "
              f"bad {bad[:3]}; {text.strip().splitlines()[-2:]}")
        return stopped and not bad and sum(acked) > 0
    finally:
        sh("umount", mnt, check=False)
        if name == "eio":
            sh("dmsetup", "remove", DM, check=False)
        sh("losetup", "-d", loop, check=False)
        os.remove(img)


if __name__ == "__main__":
    ok = [case(sys.argv[1], sys.argv[2], c) for c in sys.argv[3:] or EXPECT]
    sys.exit(0 if all(ok) else 1)
