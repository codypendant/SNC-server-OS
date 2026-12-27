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

Scenario `existence` (finding U7-A): after the freeze, H is a create that cannot be acknowledged. Its ObjectID is
predictable (the next sequence number of the same lease), so the probes target it: E1 deposit with 3 bytes of args,
E2 op 9999, E3 the create op as an exec. Control E4 targets the ID after it (never minted). A request error answered
for H reveals an object the crash then loses.

Scenario `overload` (C++ only; server run with --waiter-budget-bytes 1): after the freeze, W as above, then O1
deposit 1. The waiter budget refuses O1 E_OVERLOADED after its lookup and validate; the reply's version field shows
whether it carries W's undurable version. O2 is the same deposit to a never-minted ID, O3 a withdraw 1 that fails
validate on W's undurable balance: if O1 is refused and O2, O3 are not, the refusal itself reveals presence and the
validation outcome (finding U7-C).

Usage: repro.py cxx PATH/snc_server [refusal|existence|overload] | rust PATH/snc_rs_server [refusal|existence]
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
TYPE, OP_CREATE, GET_BALANCE, DEPOSIT, WITHDRAW = 256, 1001, 1006, 1003, 1004
STATUS = {0: "OK", 1: "E_NOT_FOUND", 2: "E_TYPE_MISMATCH", 3: "E_UNKNOWN_OP", 4: "E_BAD_ARGS", 5: "E_VERSION_CONFLICT",
          6: "E_APP", 9: "E_OVERLOADED"}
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


def start(engine, binary, data, port, log, extra=()):
    if engine == "cxx":
        cmd = [binary, "--shards", "1", "--objects", "4096", "--port", str(port), "--data-dir", data, *extra]
    else:
        cmd = [binary, "--shards", "1", "--leases", "127.0.0.1:1", "--lease-authority", "1", "--port", str(port),
               "--data-dir", data]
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


def next_id(oid, k):
    return oid[:8] + struct.pack("<Q", struct.unpack_from("<Q", oid, 8)[0] + k)


def probe(c, frame, label, wait=WAIT_S):
    c.sendall(frame)
    r = recv(c, wait)
    print(f"{label:38s}{show(r, wait)}")
    return r


def main():
    args = sys.argv[1:]
    if len(args) == 2:
        args.append("refusal")
    if len(args) != 3 or args[0] not in ("cxx", "rust") or args[2] not in ("refusal", "existence", "overload") or \
            (args[0], args[2]) == ("rust", "overload"):
        print(__doc__, file=sys.stderr)
        return 2
    engine, binary, scenario = args[0], os.path.abspath(args[1]), args[2]
    extra = ("--waiter-budget-bytes", "1") if scenario == "overload" else ()
    work = tempfile.mkdtemp(prefix="snc-u7-")
    img, snap, mnt = f"{work}/disk.img", f"{work}/snap.img", f"{work}/mnt"
    log = open(f"{work}/server.log", "w")
    port = 24000 + os.getpid() % 4000
    sh("truncate", "-s", "256M", img)
    sh("mkfs.ext4", "-q", img)
    loop = mount(img, mnt)
    proc = None
    frozen = False
    create = struct.pack("<qQBB6x64s96s", 100, 1, 1, 1, b"e", b"n")
    r = {}
    try:
        proc, c0 = start(engine, binary, f"{mnt}/data", port, log, extra)
        c0.sendall(req(CREATE, 0, TYPE, 1, body=create))
        rc = recv(c0, 10)
        assert rc and rc["status"] == "OK" and rc["durable"], f"create: {rc}"
        acct = rc["id"]
        print(f"engine {engine}, scenario {scenario}: account created, balance 100, version 1, acknowledged durable")

        conns = [socket.create_connection(("127.0.0.1", port), 5) for _ in range(6)]
        sh("fsfreeze", "-f", mnt)
        frozen = True
        shutil.copyfile(img, snap)
        print("filesystem frozen; power-loss image taken")

        if scenario in ("refusal", "overload"):
            r["held"] = probe(conns[0], req(EXEC, 0, WITHDRAW, 2, acct, body=amount(100)),
                              "W  withdraw 100 (DURABLE):", 0.5)
        if scenario == "refusal":
            r["p1"] = probe(conns[1], req(EXEC, 0, WITHDRAW, 3, acct, body=amount(50)), "P1 withdraw 50:")
            r["p2"] = probe(conns[2], req(EXEC, 0, DEPOSIT, 4, acct, expected=1, body=amount(1)),
                            "P2 deposit 1, expected_version 1:")
            r["p3"] = probe(conns[3], req(EXEC, 0, GET_BALANCE, 5, acct), "P3 get_balance (default):")
            r["p4"] = probe(conns[4], req(EXEC, ALLOW_UNDURABLE, GET_BALANCE, 6, acct), "P4 get_balance (allow_undurable):")
        elif scenario == "overload":
            r["o1"] = probe(conns[1], req(EXEC, 0, DEPOSIT, 3, acct, body=amount(1)), "O1 deposit 1 (DURABLE):")
            r["o2"] = probe(conns[2], req(EXEC, 0, DEPOSIT, 4, next_id(acct, 1), body=amount(1)),
                            "O2 deposit 1, never-minted ID:")
            r["o3"] = probe(conns[3], req(EXEC, 0, WITHDRAW, 5, acct, body=amount(1)), "O3 withdraw 1 (DURABLE):")
        else:
            hid = next_id(acct, 1)
            r["held"] = probe(conns[0], req(CREATE, 0, TYPE, 2, body=create), "H  create (always durable):", 0.5)
            r["e1"] = probe(conns[1], req(EXEC, 0, DEPOSIT, 3, hid, body=b"xyz"), "E1 deposit, 3-byte args, H's ID:")
            r["e2"] = probe(conns[2], req(EXEC, 0, 9999, 4, hid), "E2 op 9999, H's ID:")
            r["e3"] = probe(conns[3], req(EXEC, 0, OP_CREATE, 5, hid, body=create), "E3 create op as exec, H's ID:")
            r["e4"] = probe(conns[4], req(EXEC, 0, 9999, 6, next_id(acct, 2)), "E4 op 9999, unminted ID (control):")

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
        target = acct if scenario != "existence" else next_id(acct, 1)
        c.sendall(req(EXEC, 0, GET_BALANCE, 7, target))
        rr = recv(c, 10)
        proc.kill()
        proc.wait()
    finally:
        umount(mnt, loop)
    print(f"recovered ({'H' if scenario == 'existence' else 'account'}): {show(rr)}")

    bad = []
    st = lambda k: r.get(k) and r[k]["status"]
    if scenario == "refusal":
        bal = struct.unpack_from("<q", rr["body"])[0]
        if st("p1") == "E_APP" and bal >= 50:
            bad.append(f"P1 refused INSUFFICIENT_FUNDS, but the recovered balance is {bal} and W was never acknowledged")
        if st("p2") == "E_VERSION_CONFLICT" and rr["version"] == 1:
            bad.append(f"P2 refused with version {r['p2']['version']}, but the recovered version is 1")
        if st("p3") == "OK":
            bad.append("control P3: a default read was answered from undurable state")
    elif scenario == "overload":
        if r.get("o1") and r["o1"]["version"] > rr["version"]:
            bad.append(f"O1 {st('o1')} carried version {r['o1']['version']}; the recovered version is {rr['version']}")
        if st("o1") == "E_OVERLOADED" and st("o2") == "E_NOT_FOUND":
            bad.append("O1 E_OVERLOADED vs O2 E_NOT_FOUND: under the same pressure the status tells a present ID from an "
                       "absent one (U7-C)")
        if st("o1") == "E_OVERLOADED" and st("o3") == "E_APP":
            bad.append("O1 E_OVERLOADED vs O3 E_APP: the status tells whether validate passed on undurable state (U7-C)")
    else:
        for k in ("e1", "e2", "e3"):
            if r.get(k) and r[k]["status"] != "E_NOT_FOUND" and rr["status"] == "E_NOT_FOUND":
                bad.append(f"{k.upper()} answered {st(k)} for H, an object the crash lost (it answers E_NOT_FOUND now)")
        if st("e4") not in (None, "E_NOT_FOUND"):
            bad.append(f"control E4 answered {st('e4')}")
    if r.get("held") is not None:
        print("INCONCLUSIVE: the held request was acknowledged, so its write did not block on the frozen filesystem")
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
