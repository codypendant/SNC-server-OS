#!/usr/bin/env python3
"""N1 at snc_server (docs/AFR_SPACE_LINEAGE.md section 4): a directory that can
mint takes its space UUID from the generator or the --control map, never from
--space-uuid. Each refusal leaves the data directory as it was (absent).
  S1 a new primary with --space-uuid; S2 a new static --cluster member with it;
  S3 --control with --space-uuid (refused before the map is fetched or stored);
     an explicit nil --space-uuid, refused at parsing;
  S4 --rejoin on an empty directory: without --space-uuid; the peer
     unreachable, a standby, or a primary of another space; S5 --rejoin on an
     existing directory with another --space-uuid; S6 a new standby takes
     --space-uuid, and --rejoin on an empty directory joins a primary of that
     space as its standby (seeded and started, holding that space).
Usage: test_space_n1.py BUILD_DIR"""
import os
import queue
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time

from ports import free_ports  # noqa: E402
import test_startup_errors as se  # noqa: E402
import witness_state  # noqa: E402

BUILD = sys.argv[1] if len(sys.argv) > 1 else "build"
N1 = "never supplied (N1)"
U = "4e" * 16


def absent(d, what):
    assert not os.path.exists(d) or not os.listdir(d), f"{what}: wrote {se.listing(d)}"


def main():
    work = tempfile.mkdtemp(prefix="snc-n1-")
    procs = []
    try:
        port, link, lport, p_adm, s_adm, s_repl, s_cli, j_repl = free_ports(8)
        procs.append(subprocess.Popen(witness_state.lease_authority(BUILD, str(lport), f"{work}/lease"),
                                      stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT))
        la = ["--leases", f"127.0.0.1:{lport}", "--lease-authority", witness_state.authority_id(BUILD, lport)]
        base = ["--shards", "1", "--objects", "1000", "--port", str(port)] + la
        d = f"{work}/d"

        se.refused(base + ["--data-dir", d, "--space-uuid", U], N1, code=1)
        absent(d, "S1")
        se.refused(base + ["--data-dir", d, "--space-uuid", U, "--cluster", f"127.0.0.1:{link}:1",
                           "--group", "0", "--member", "0", "--links-generation-min", "1"], N1, code=1)
        absent(d, "S2")
        se.refused(base + ["--data-dir", d, "--space-uuid", U, "--control", "127.0.0.1:1", "--node-id", "1"],
                   "never --space-uuid (N1)")
        absent(d, "S3")
        # The nil UUID is "none given": named explicitly, it is refused at parsing, with or without --control.
        for extra in ([], ["--control", "127.0.0.1:1", "--node-id", "1"]):
            se.refused(base + ["--data-dir", d, "--space-uuid", "0" * 32] + extra, "not all zero")
            absent(d, "S3 nil")
        print("S1-S3 --space-uuid on a new primary, a new static cluster member and with --control: refused, "
              "nothing written")

        rejoin = ["--rejoin", f"{j_repl},127.0.0.1:{p_adm},127.0.0.1:1"]
        se.refused(base + ["--data-dir", d] + rejoin, "needs --space-uuid")
        absent(d, "S4 no --space-uuid")
        se.refused(base + ["--data-dir", d, "--space-uuid", U] + rejoin, N1, code=1)
        absent(d, "S4 peer unreachable")
        # A standby of U answers at the peer's admin port.
        sb = subprocess.Popen([se.SERVER, "--shards", "1", "--objects", "1000", "--port", str(s_cli),
                               "--data-dir", f"{work}/s", "--admin-port", str(p_adm), "--standby", str(s_repl),
                               "--space-uuid", U] + la, stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT)
        procs.append(sb)
        wait_port(p_adm)
        text = se.refused(base + ["--data-dir", d, "--space-uuid", U] + rejoin, N1, code=1)
        assert "the other node is a standby" in text, text
        absent(d, "S4 peer a standby")
        sb.terminate()
        sb.wait(timeout=30)
        # A primary of another space (generated) answers there.
        q = subprocess.Popen([se.SERVER, "--shards", "1", "--objects", "1000", "--port", str(s_cli),
                              "--data-dir", f"{work}/q", "--admin-port", str(p_adm)] + la,
                             stdout=subprocess.DEVNULL, stderr=subprocess.STDOUT)
        procs.append(q)
        wait_port(p_adm)
        text = se.refused(base + ["--data-dir", d, "--space-uuid", U] + rejoin, N1, code=1)
        assert "the other node is not primary" in text, text
        absent(d, "S4 peer a primary of another space")
        q.terminate()
        q.wait(timeout=30)
        print("S4 --rejoin on an empty directory: refused without --space-uuid, and with it when the peer is "
              "unreachable, a standby or a primary of another space; nothing written")

        # S5: an existing directory (its generated space), named with another.
        se.run(base + ["--data-dir", d])
        before = se.listing(d)
        se.refused(base + ["--data-dir", d, "--space-uuid", U] + rejoin, "not this data directory's space")
        assert se.listing(d) == before
        print("S5 --rejoin on an existing directory with another --space-uuid: refused, unchanged")

        # S6: a standby takes --space-uuid; --rejoin on an empty directory joins the primary of that space.
        shutil.rmtree(f"{work}/s")
        p = subprocess.Popen([se.SERVER, "--shards", "1", "--objects", "1000", "--port", str(s_cli),
                              "--data-dir", f"{work}/p", "--admin-port", str(p_adm), "--accept-acked-write-loss",
                              "--replica-of", f"127.0.0.1:{j_repl}", "--seed-port", str(s_repl)] + la,
                             stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        procs.append(p)
        mine = re.search(r"^space uuid (\w+)", wait_line(p, r"^space uuid "))[1]
        wait_port(p_adm)
        j = subprocess.Popen([se.SERVER] + base + ["--data-dir", f"{work}/j", "--space-uuid", mine,
                             "--rejoin", f"{j_repl},127.0.0.1:{p_adm},127.0.0.1:{s_repl}"],
                             stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        procs.append(j)
        # Printed only once the engine has started (seeded), with the space it holds.
        line = wait_line(j, r"^space uuid ")
        assert line.startswith(f"space uuid {mine}  standby,"), line
        print("S6 --rejoin on an empty directory with the primary's --space-uuid: joins it as its standby")
        print("test_space_n1: ok")
    finally:
        for p in procs:
            if p.poll() is None:
                p.kill()
            p.wait()
        shutil.rmtree(work, ignore_errors=True)


def wait_line(proc, pattern, timeout=60):
    q = queue.Queue()
    threading.Thread(target=lambda: [q.put(x) for x in proc.stdout] + [q.put(None)], daemon=True).start()
    t_end = time.time() + timeout
    seen = []
    while True:
        try:
            x = q.get(timeout=max(0.0, t_end - time.time()))
        except queue.Empty:
            raise AssertionError(f"no line matching {pattern!r} in {timeout} s: {''.join(seen)}")
        if x is None:
            raise AssertionError(f"exited ({proc.wait()}) before {pattern!r}: {''.join(seen)}")
        seen.append(x)
        if re.search(pattern, x):
            return x


def wait_port(port, timeout=30):
    import socket
    import time
    t_end = time.time() + timeout
    while time.time() < t_end:
        try:
            socket.create_connection(("127.0.0.1", port), 0.2).close()
            return
        except OSError:
            time.sleep(0.05)
    raise AssertionError(f"port {port} never opened")


if __name__ == "__main__":
    main()
