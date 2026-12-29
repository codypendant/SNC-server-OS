#!/usr/bin/env python3
"""Spec C7 against snc_rs_server with real storage faults (root, loop devices, device-mapper).

A client pipelines deposits on 64 accounts. A fault is armed either under that load ("run") or before the next
start ("open"):
  eio                 run   the device-mapper table is switched to the error target
  enospc              run   the filesystem is nearly full before the run
  rollover            run   no inode is left, so the WAL segment after the next cannot be prepared
  sync                run   ext4 data=journal (writes land in the page cache), then the error target: the flush's
                            sync fails after its write succeeded (strace shows both)
  header-write-run    run   failpoint at the 3rd segment creation (rollover; a first start makes two): header write,
  header-sync-run           header sync, directory sync. The server is built with --features faults; SNC_FAULT=POINT:N
  dir-sync-run
  header-write-open   open  the same failpoints at the 1st segment creation of the next start
  header-sync-open
  dir-sync-open
  set-len-run/-open         failpoint at sizing a new segment: the one prepared after a rollover (the 4th), and at open
  rename-run/-open          and at giving it its name
  recovered-sync      open  dm-flakey fails every write and flush, reads pass: syncing the recovered segments fails
  read                open  the error target covers the oldest segment's first record block, caches dropped:
                            recovery's read fails (strace shows EIO)
The server must stop with the expected exit and message, and must not serve after a failed open. Each case also runs
unarmed as a control, which must keep serving. Then the storage is restored, the server restarted, and every
account must hold its start balance plus between its acknowledged and its sent deposits.
Prints one line per run and appends it to WORKDIR/c7.jsonl as it finishes; a failed run keeps its image. Exit 0 iff every run holds.

Usage: SNC_SERVER_ARGS=... c7.py SERVER WORKDIR [CASE...]   (the lease flags from tools/ci_lease_authority.sh)
"""
import hashlib
import json
import os
import re
import signal
import socket
import struct
import subprocess
import sys
import threading
import time

import rs

ABRT = -signal.SIGABRT
CASES = {
    "eio": ("run", ABRT, "WAL write failed"),
    "enospc": ("run", ABRT, "WAL write failed"),
    "rollover": ("run", ABRT, "preparing the next WAL segment failed"),
    "sync": ("run", ABRT, "WAL sync failed"),
    "header-write-run": ("run", ABRT, "WAL segment rollover failed: segment header write"),
    "header-sync-run": ("run", ABRT, "WAL segment rollover failed: segment header sync"),
    "dir-sync-run": ("run", ABRT, "WAL segment rollover failed: segment directory sync"),
    "header-write-open": ("open", ABRT, "snc storage: segment header write"),
    "header-sync-open": ("open", ABRT, "snc storage: segment header sync"),
    "dir-sync-open": ("open", ABRT, "snc storage: segment directory sync"),
    "set-len-run": ("run", ABRT, "preparing the next WAL segment failed: segment sizing"),
    "set-len-open": ("open", ABRT, "snc storage: segment sizing"),
    "rename-run": ("run", ABRT, "WAL segment rollover failed: segment rename"),
    "rename-open": ("open", ABRT, "snc storage: segment rename"),
    "recovered-sync": ("open", ABRT, "syncing recovered WAL segments failed"),
    "read": ("open", ABRT, "snc storage: cannot read WAL segment"),
}
DM_CASES = {"eio", "sync", "recovered-sync", "read"}
STRACE = {"sync": "pwrite64,fdatasync", "recovered-sync": "fsync,fdatasync", "read": "read"}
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


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def launch(cmd, port, log, env=None):
    """Starts the server; returns it and whether it answered a request before exiting: it listens before it opens."""
    p = subprocess.Popen(cmd + ["--port", str(port)], stderr=log, env=env, start_new_session=True)
    end = time.time() + 40
    while time.time() < end:
        try:
            with socket.create_connection(("127.0.0.1", port), 20) as s:
                s.sendall(frame(EXEC, GET_BALANCE, 0))
                if next(replies(s), None):
                    return p, True
        except OSError:
            if p.poll() is not None:
                return p, False
            time.sleep(0.025)
    stop(p)
    return p, False


def stop(p, sig=signal.SIGTERM):
    """Signals the server's whole session, so a server under strace goes too, and waits for it."""
    try:
        os.killpg(p.pid, sig)
        p.wait(30)
    except ProcessLookupError:
        p.wait()
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL)
        p.wait()


def load(port, fault, until):
    """Creates the accounts, then deposits 1 round robin until the server goes away or `until()`."""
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
            if time.time() > end or until():
                break
            send(1)
    except OSError:
        pass
    fault.join()
    return ids, sent, acked, s


def balances(port, ids):
    s = socket.create_connection(("127.0.0.1", port), 30)
    s.sendall(b"".join(frame(EXEC, GET_BALANCE, i, x) for i, x in enumerate(ids)))
    out = [None] * len(ids)
    r = replies(s)
    for _ in ids:
        st, i, _, body = next(r)
        out[i] = struct.unpack_from("<q", body)[0] if st == 0 else None
    return out


def segments(data):
    d = os.path.join(data, "wal", "s000")
    return sorted(os.path.join(d, f) for f in os.listdir(d) if f.endswith(".wal")) if os.path.isdir(d) else []


def digest(data):
    h = hashlib.sha256()
    for f in segments(data) + [os.path.join(data, "superblock.a"), os.path.join(data, "superblock.b")]:
        if os.path.exists(f):
            h.update(f.encode())
            with open(f, "rb") as fh:
                h.update(fh.read())
    return h.hexdigest()[:16]


def first_failure(lines, name):
    """The first failed traced syscall, if it is the one the case is about; else None (the fault was not reached).
    For `sync` it must follow a full pwrite64 by the same thread on the same segment."""
    i = next((i for i, x in enumerate(lines) if " = -1 E" in x), None)
    if i is None:
        return None
    bad = lines[i]
    m = re.match(r"(\d+)\s+(\w+)\((\d+<[^>]*\.wal>).* = -1 (E\w+)", bad)
    want = {"sync": ("fdatasync", {"EIO", "EROFS"}), "recovered-sync": ("fsync", {"EIO", "EROFS"}),
            "read": ("read", {"EIO"})}[name]
    if not m or m.group(2) != want[0] or m.group(4) not in want[1]:
        return None
    if name == "sync":
        pid, fd = m.group(1), m.group(3)
        prev = next((x for x in reversed(lines[:i]) if x.startswith(pid + " ") and "pwrite64(" in x), "")
        w = re.match(rf"{pid}\s+pwrite64\({re.escape(fd)}, .*, (\d+), \d+\) = (\d+)$", prev)
        if not w or w.group(1) != w.group(2):
            return None
        return [prev, bad]
    return [bad]


def selftest():
    seg1, seg2 = "4</m/data/wal/s000/0000000000000001.wal>", "5</m/data/wal/s000/0000000000000002.wal>"
    ok = [f"7 pwrite64({seg1}, \"\"..., 4096, 8192) = 4096", f"7 fdatasync({seg1}) = -1 EIO (Input/output error)"]
    assert first_failure(ok, "sync") == ok
    assert first_failure([ok[0], ok[1].replace("EIO", "EROFS")], "sync")
    assert first_failure([ok[0].replace(seg1, seg2), ok[1]], "sync") is None  # write on another segment
    assert first_failure([ok[0].replace("= 4096", "= 512"), ok[1]], "sync") is None  # short write
    assert first_failure([ok[0].replace("7 ", "8 ", 1), ok[1]], "sync") is None  # another thread
    assert first_failure([ok[0], ok[1].replace("EIO", "ENOSPC")], "sync") is None
    assert first_failure([ok[0].replace("= 4096", "= -1 EIO (Input/output error)"), ok[1]], "sync") is None
    assert first_failure([f"7 read({seg1}, 0x1, 99) = -1 EIO (x)"], "read")
    assert first_failure([f"7 read(3</m/data/superblock.a>, 0x1, 99) = -1 EIO (x)"], "read") is None


def table(rows):
    sh("dmsetup", "load", DM, "--table", "\n".join(rows))
    sh("dmsetup", "suspend", "--nolockfs", DM)
    sh("dmsetup", "resume", DM)


def read_fault(loop, seg):
    """The error target over the segment's first record block (file offset 4096), linear elsewhere."""
    out = sh("filefrag", "-v", "-b512", seg)
    for m in re.finditer(r"^\s*\d+:\s+(\d+)\.\.\s*(\d+):\s+(\d+)\.\.", out, re.M):
        lo, hi, phys = map(int, m.groups())
        if lo <= 8 <= hi:
            at, size = phys + 8 - lo, int(sh("blockdev", "--getsz", loop))
            table([f"0 {at} linear {loop} 0", f"{at} 8 error", f"{at + 8} {size - at - 8} linear {loop} {at + 8}"])
            return at
    sys.exit(f"no extent at sector 8 of {seg}: {out}")


def case(server, work, name, armed):
    site, code, msg = CASES[name]
    rec = {"case": name, "armed": armed, "site": site}
    tag = f"{name}{'' if armed else '-control'}"
    img, mnt = os.path.join(work, f"c7-{tag}.img"), os.path.join(work, "c7mnt")
    data = os.path.join(mnt, "data")
    os.makedirs(mnt, exist_ok=True)
    with open(img, "wb") as f:
        f.truncate((256 if name == "enospc" else 512) << 20)
    loop = sh("losetup", "--find", "--show", img)
    linear = f"0 {sh('blockdev', '--getsz', loop)} linear {loop} 0"
    dev, opts = loop, "noatime,data=journal" if name == "sync" else "noatime"
    if name in DM_CASES:
        sh("dmsetup", "create", DM, "--table", linear)
        dev = f"/dev/mapper/{DM}"
    log = open(os.path.join(work, f"c7-{tag}.log"), "w+")
    trace = os.path.join(work, f"c7-{tag}.strace")
    keep = True
    try:
        sh("mkfs.ext4", "-q", "-m", "0", "-N", "64", "-E", "nodiscard", dev)
        sh("mount", "-o", opts, dev, mnt)
        rec["storage"] = f"{dev} ext4 {opts}"
        filler = os.path.join(mnt, "filler")
        if name == "enospc":
            st = os.statvfs(mnt)
            # 6 MiB left for the WAL once init has allocated both superblock files in full.
            sh("fallocate", "-l", str(st.f_bfree * st.f_frsize - (6 << 20) - 2 * 8404992), filler)
        cmd = [server, *rs.ARGS, "--data-dir", data]
        traced = ["strace", "-f", "-qq", "-yy", "-s", "0", "--seccomp-bpf", "-o", trace,
                  "-e", f"trace={STRACE.get(name, '')}"] + cmd
        env = None
        if name.endswith(("-run", "-open")) and armed:
            nth = 1 if site == "open" else 4 if name == "set-len-run" else 3
            env = dict(os.environ, SNC_FAULT=f"{name.rsplit('-', 1)[0]}:{nth}")
        run_cmd = traced if site == "run" and name in STRACE and armed else cmd
        port = free_port()
        proc, up = launch(run_cmd, port, log, env if site == "run" else None)
        assert up, "server did not start"
        def space(what):
            import glob
            st = os.statvfs(mnt)
            res = "".join(open(f).read().strip() for f in glob.glob(f"/sys/fs/ext4/{os.path.basename(dev)}/reserved_clusters"))
            print("SPACE", what, st.f_bfree * 4, st.f_bavail * 4, "reserved", res, [(os.path.relpath(f, data), os.stat(f).st_blocks // 2)
                  for f in glob.glob(data + "/**", recursive=True) if os.path.isfile(f)], flush=True)
        if name == "enospc":
            space("start")
        fill = os.path.join(mnt, "fill")
        if name == "rollover":
            os.mkdir(fill)
            try:
                for i in range(1 << 20):
                    open(os.path.join(fill, str(i)), "w").close()
            except OSError:
                pass

        def fail():
            if armed and name == "eio":
                time.sleep(1)
                sh("dmsetup", "load", DM, "--table", f"0 {sh('blockdev', '--getsz', loop)} error")
                sh("dmsetup", "resume", DM)
            elif armed and name == "sync":
                time.sleep(1)  # no freeze: its thaw writes the superblock, which would abort the journal first
                table([f"0 {sh('blockdev', '--getsz', loop)} error"])
        t0 = time.time()
        if armed and site == "run":
            until = lambda: False  # noqa: E731
        elif name.endswith("-run") or name == "rollover":
            until = lambda: len(segments(data)) >= 2  # noqa: E731
        else:
            until = lambda: time.time() - t0 > 3  # noqa: E731
        try:
            ids, sent, acked, conn = load(port, threading.Thread(target=fail), until)
        except StopIteration:
            time.sleep(1)
            space("EARLY END")
            print("EXIT", proc.poll(), flush=True)
            log.seek(0)
            print(log.read(), flush=True)
            raise
        if armed and site == "run":
            try:
                proc.wait(30)
            except subprocess.TimeoutExpired:
                stop(proc, signal.SIGKILL)
            rec["exit"] = proc.returncode
        else:
            rec["alive_after_load"] = proc.poll() is None
            rec["segments"] = len(segments(data))
            stop(proc)
        conn.close()
        rec.update(acked=sum(acked), sent=sum(sent))
        if site == "open":
            sh("sync")
            before = digest(data)
            if armed and name == "recovered-sync":
                size = sh("blockdev", "--getsz", loop)
                table([f"0 {size} flakey {loop} 0 0 3600 1 error_writes"])
            elif armed and name == "read":
                rec["error_sector"] = read_fault(loop, segments(data)[0])
            if name in DM_CASES:
                with open("/proc/sys/vm/drop_caches", "w") as f:
                    f.write("3\n")
            fenv = dict(os.environ, SNC_FAULT=env["SNC_FAULT"]) if env else None
            port = free_port()
            proc, up = launch(traced if name in STRACE and armed else cmd, port, log, fenv)
            rec["served"] = up
            if up:
                stop(proc)
            rec["exit"] = None if up else proc.returncode
            if name in DM_CASES:
                table([linear])
            rec["files_unchanged"] = digest(data) == before
        if name in DM_CASES:
            if subprocess.run(["umount", mnt]).returncode:
                sh("umount", "-l", mnt, check=False)
            sh("dmsetup", "load", DM, "--table", linear)
            sh("dmsetup", "resume", DM)
            r = subprocess.run(["e2fsck", "-fy", dev], capture_output=True)
            if r.returncode > 1:
                sys.exit(f"e2fsck {r.returncode}")
            sh("mount", "-o", opts, dev, mnt)
        elif name == "enospc":
            os.remove(filler)
        elif name == "rollover":
            sh("rm", "-rf", fill)
        port = free_port()
        proc, up = launch(cmd, port, log)
        rec["restarted"] = up
        got = [None] * ACCOUNTS
        if up:
            try:
                got = balances(port, ids)
            except (OSError, StopIteration) as e:
                rec["restart_error"] = repr(e)
            stop(proc)
        else:
            proc.wait()
        rec["recovered"] = None if None in got else sum(got) - START * ACCOUNTS
        bad = [(i, got[i], START + acked[i], START + sent[i]) for i in range(ACCOUNTS)
               if got[i] is None or not START + acked[i] <= got[i] <= START + sent[i]]
        rec["bad"] = bad[:3]
        log.seek(0)
        text = log.read()
        rec["direct_io"] = sorted(set(re.findall(r"direct_io (\w+)", text)))
        rec["log"] = [x for x in text.splitlines() if x.startswith("snc") and " port " not in x][:4]
        if armed:
            if name in STRACE:
                rec["observed"] = first_failure(open(trace).read().splitlines(), name)
            elif name.endswith(("-run", "-open")):
                rec["observed"] = [x for x in text.splitlines() if "fault injected" in x]
            stopped = rec["exit"] == code and msg in text and (code != 1 or "open: Io(" in text)
            reached = rec.get("observed", True) not in (None, [])
            ok = stopped and reached and not rec.get("served") and (site == "run" or name.endswith("-open")
                                                                     or rec["files_unchanged"])
            rec["verdict"] = "PASS" if ok and reached and not bad else "UNTESTED" if not reached else "FAIL"
        else:
            kept = rec["alive_after_load"] and rec.get("served", True)
            rolled = not (name.endswith("-run") or name == "rollover") or rec.get("segments", 0) >= 2
            rec["verdict"] = "PASS" if kept and rolled and not bad and sum(acked) > 0 else "FAIL"
        if armed and sum(acked) == 0:
            rec["verdict"] = "FAIL"
        keep = rec["verdict"] != "PASS"
        print(json.dumps(rec), flush=True)
        with open(os.path.join(work, "c7.jsonl"), "a") as f:
            f.write(json.dumps(rec) + "\n")
        return rec
    finally:
        sh("umount", mnt, check=False)
        if name in DM_CASES:
            sh("dmsetup", "remove", DM, check=False)
        sh("losetup", "-d", loop, check=False)
        if not keep:
            os.remove(img)
            if os.path.exists(trace) and os.path.getsize(trace) > 1 << 20:
                os.remove(trace)


if __name__ == "__main__":
    selftest()
    server, work = sys.argv[1], sys.argv[2]
    recs = []
    for n in sys.argv[3:] or list(CASES):
        if n not in ("eio", "enospc", "rollover"):
            recs.append(case(server, work, n, False))
        recs.append(case(server, work, n, True))
    sys.exit(0 if all(r["verdict"] == "PASS" for r in recs) else 1)
