#!/usr/bin/env python3
"""Two-pass rsync backup (docs/AFR_BACKUP_RESTORE.md 4.1, Codex HOLD item 2 at 1410a4d): a standalone node with
--checkpoint-s 1, so checkpoint directories present at pass one are gone at the stop. Pass one while running,
pass two stopped, into a dedicated staging directory.

  P1  pass two `rsync -a --checksum` (no --delete): the stage keeps entries the stopped tree no longer has.
  P2  pass two `rsync -a --checksum --delete`: the stage equals the stopped tree (diff -r clean); the copy put
      back as in section 4.2 starts and serves the balance acknowledged before the stop.

Exit 0 when both match the recorded outcomes. Needs rsync. Usage: rsync_two_pass.py BUILD_DIR
"""
import os
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "..", "tests"))
import test_async_failover as af  # noqa: E402
import test_fail_closed as fc  # noqa: E402
import witness_state  # noqa: E402

BUILD = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else "build")
af.BUILD = BUILD
ARGS = struct.pack("<qQBB6s64s96s", 1000, 1, 1, 1, b"", b"e", b"n")


def tree(d):
    return sorted(os.path.relpath(os.path.join(r, f), d) for r, ds, fs in os.walk(d) for f in fs + ds)


def ckpts(d):
    return sorted(os.listdir(f"{d}/ckpt"))


def run(delete):
    work = tempfile.mkdtemp(prefix="snc-rsync-")
    procs = []
    try:
        lport, cli, adm = af.free_ports(3)
        procs.append(af.Proc(witness_state.lease_authority(BUILD, str(lport), f"{work}/lease")))
        args = [f"{BUILD}/snc_server", "--objects", "4096", "--shards", "1", "--port", str(cli), "--admin-port",
                str(adm), "--data-dir", f"{work}/d", "--checkpoint-s", "1", "--leases", f"127.0.0.1:{lport}",
                "--lease-authority", witness_state.authority_id(BUILD, lport)]
        n = af.Proc(args)
        procs.append(n)
        assert af.wait_port(adm), n.text()
        st, _, a, _ = fc.request(cli, 2, fc.ACCOUNT, b"\0" * 16, ARGS)
        assert st == 0
        fc.wait(lambda: ckpts(f"{work}/d") != [], "a checkpoint", 20)
        subprocess.run(["rsync", "-a", f"{work}/d/", f"{work}/stage/"], check=True)
        first = ckpts(f"{work}/stage")
        assert fc.request(cli, 1, fc.OP_DEPOSIT, a, struct.pack("<qQ", 1, 1))[0] == 0
        fc.wait(lambda: not set(first) & set(ckpts(f"{work}/d")), "pass one's checkpoints replaced", 20)
        n.signal(signal.SIGTERM)
        n.p.wait(timeout=30)
        cmd = ["rsync", "-a", "--checksum"] + (["--delete"] if delete else [])
        subprocess.run(cmd + [f"{work}/d/", f"{work}/stage/"], check=True)
        extra = sorted(set(tree(f"{work}/stage")) - set(tree(f"{work}/d")))
        if not delete:
            assert extra and all(e.startswith("ckpt/") for e in extra), extra
            print(f"P1: no --delete: the stage keeps {len(extra)} entries gone from the stopped tree: {extra[:4]}")
            return
        assert not extra and subprocess.run(["diff", "-r", f"{work}/d", f"{work}/stage"]).returncode == 0
        shutil.rmtree(f"{work}/d")
        shutil.copytree(f"{work}/stage", f"{work}/d")
        os.unlink(f"{work}/d/history")
        n = af.Proc(args)
        procs.append(n)
        assert af.wait_port(adm), n.text()
        st, _, _, body = fc.request(cli, 1, fc.OP_GET_BALANCE, a)
        assert st == 0 and struct.unpack_from("<q", body, 0)[0] == 1001, st
        print("P2: --delete: the stage equals the stopped tree (diff -r clean); put back with history deleted, it starts "
              "and serves the deposit acknowledged before the stop (1001)")
    finally:
        for p in procs:
            p.stop()
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    try:
        run(False)
        run(True)
    except AssertionError as e:
        print("OUTCOME CHANGED:", e)
        sys.exit(1)
