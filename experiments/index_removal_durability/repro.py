#!/usr/bin/env python3
"""AFR-R-36 crash reproduction: an index lookup answered from an undurable removal. C++ snc_server. Needs root.

Same power-loss method as experiments/u7_refusal_durability/repro.py: the data directory is ext4 on a loop
device; account alice@x (balance 0, so it may be deleted) is created and acknowledged durable; the filesystem is frozen and the backing
image copied (the disk a power loss at that instant leaves). Then, each on its own connection:

  W   a write to alice, DURABLE: `delete` removes her; `rekey` sets her email to bob@x; `deposit` deposits 1
      (her key unchanged). Its WAL write blocks.
  L1  INDEX lookup alice@x
  L2  INDEX lookup bob@x (rekey only; an undurable addition, hidden today: control)
  L3  get_balance alice (default; control, waits for durability)

The server is killed, the copy is served, and alice@x is looked up again. L1 answering "no entry" while the
recovered index still finds alice is the violation.

Usage: repro.py PATH/snc_server [delete|rekey|deposit]   Exit 0 = ran (verdict printed), 2 = could not run.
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

EXEC, CREATE, DELETE, INDEX = 1, 2, 3, 6
TYPE, OP_SET_EMAIL, OP_GET_BALANCE, EMAIL_INDEX = 256, 1005, 1006, 1
WAIT_S = 2.0


def sh(*cmd):
    return subprocess.run(cmd, check=True, capture_output=True, text=True).stdout.strip()


def req(kind, op, req_id, target=b"\0" * 16, body=b""):
    return struct.pack("<IBBHIIQ", 48 + len(body), kind, 0, 0, op, 0, req_id) + target + struct.pack("<Q", 0) + body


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
    n, _, flags, st = struct.unpack_from("<IBBH", buf)
    return {"status": st, "durable": bool(flags & 1), "id": buf[24:40], "body": buf[48:n]}


def lookup_frame(req_id, email):
    return req(INDEX, EMAIL_INDEX, req_id, body=struct.pack("<II", 16, 0) + email)


def ids(r):
    return None if r is None else [r["body"][i:i + 16].hex() for i in range(0, len(r["body"]), 16)]


def probe(c, frame, label, wait=WAIT_S):
    c.sendall(frame)
    r = recv(c, wait)
    if r is None:
        text = f"no answer within {wait} s (withheld)"
    elif label.startswith("L3"):
        text = f"status={r['status']}"
    else:
        text = f"status={r['status']} ids={len(ids(r))}"
    print(f"{label:40s}{text}")
    return r


def start(binary, data, port, log):
    p = subprocess.Popen([binary, "--shards", "1", "--objects", "4096", "--port", str(port), "--data-dir", data],
                         stdout=log, stderr=log)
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
    for _ in range(100):  # a killed io_uring user releases its files asynchronously
        if subprocess.run(["umount", mnt], capture_output=True).returncode == 0:
            break
        time.sleep(0.1)
    else:
        raise RuntimeError(f"cannot unmount {mnt}")
    subprocess.run(["losetup", "-d", loop], capture_output=True)


def main():
    args = sys.argv[1:]
    if len(args) == 1:
        args.append("delete")
    if len(args) != 2 or args[1] not in ("delete", "rekey", "deposit"):
        print(__doc__, file=sys.stderr)
        return 2
    binary, scenario = os.path.abspath(args[0]), args[1]
    work = tempfile.mkdtemp(prefix="snc-r36-")
    img, snap, mnt = f"{work}/disk.img", f"{work}/snap.img", f"{work}/mnt"
    log = open(f"{work}/server.log", "w")
    port = 26000 + os.getpid() % 4000
    sh("truncate", "-s", "256M", img)
    sh("mkfs.ext4", "-q", img)
    loop = mount(img, mnt)
    proc, frozen, r = None, False, {}
    try:
        proc, c0 = start(binary, f"{mnt}/data", port, log)
        c0.sendall(req(CREATE, TYPE, 1, body=struct.pack("<qQBB6x64s96s", 0, 1, 7, 1, b"alice@x", b"n")))
        rc = recv(c0, 10)
        assert rc and rc["status"] == 0 and rc["durable"], f"create: {rc}"
        alice = rc["id"]
        c0.sendall(lookup_frame(2, b"alice@x"))
        assert ids(recv(c0, 10)) == [alice.hex()]
        print(f"scenario {scenario}: alice@x created, acknowledged durable, index finds her")

        conns = [socket.create_connection(("127.0.0.1", port), 5) for _ in range(4)]
        sh("fsfreeze", "-f", mnt)
        frozen = True
        shutil.copyfile(img, snap)
        print("filesystem frozen; power-loss image taken")
        if scenario == "delete":
            r["held"] = probe(conns[0], req(DELETE, 0, 3, alice), "W  delete alice (DURABLE):", 0.5)
        elif scenario == "deposit":
            r["held"] = probe(conns[0], req(EXEC, 1003, 3, alice, struct.pack("<qQ", 1, 1)),
                              "W  deposit 1 (DURABLE):", 0.5)
        else:
            r["held"] = probe(conns[0], req(EXEC, OP_SET_EMAIL, 3, alice, struct.pack("<QB64s7x", 1, 5, b"bob@x")),
                              "W  set_email bob@x (DURABLE):", 0.5)
        r["l1"] = probe(conns[1], lookup_frame(4, b"alice@x"), "L1 INDEX alice@x:")
        if scenario == "rekey":
            r["l2"] = probe(conns[2], lookup_frame(5, b"bob@x"), "L2 INDEX bob@x (control):")
        r["l3"] = probe(conns[3], req(EXEC, OP_GET_BALANCE, 6, alice), "L3 get_balance alice (control):")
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
        proc, c = start(binary, f"{mnt}/data", port + 1, log)
        c.sendall(lookup_frame(7, b"alice@x"))
        after = ids(recv(c, 10))
        proc.kill()
        proc.wait()
    finally:
        umount(mnt, loop)
    print(f"recovered: INDEX alice@x finds {len(after)} id(s)")

    bad = []
    if r["l1"] is not None and ids(r["l1"]) == [] and after == [alice.hex()]:
        bad.append("L1 said alice@x has no entry; after the crash the index finds alice")
    if r.get("l2") is not None and ids(r["l2"]):
        bad.append("control L2 showed an undurable addition")
    if r["l3"] is not None:
        bad.append("control L3: a default read was answered from undurable state")
    if r["held"] is not None:
        print("INCONCLUSIVE: the removal was acknowledged, so its write did not block on the frozen filesystem")
    elif bad:
        print("VERDICT: VIOLATION")
        for b in bad:
            print(f"  - {b}")
    else:
        print("VERDICT: no lookup answered from a removal the crash lost")
    log.close()
    shutil.rmtree(work)
    return 0


if __name__ == "__main__":
    sys.exit(main())
