#!/usr/bin/env python3
"""Duet probe for #791 item 2: new (and a few existing) data directories with a damaged or odd io_fence.
Each case is built fresh for each engine; we compare exit status, the last stderr line (directory path
normalised) and the files left. Usage: p791_fence.py TESTS_DIR CXX_BUILD WORK ENGINE_NAME=BIN ..."""
import json
import os
import shutil
import signal
import subprocess
import sys

TESTS, BUILD, WORK = sys.argv[1:4]
ENGINES = [a.split("=", 1) for a in sys.argv[4:]]
sys.path.insert(0, TESTS)
sys.argv = [sys.argv[0], BUILD]
import witness_state  # noqa: E402
import ports  # noqa: E402

MAGIC_GOOD = None


def good_fence(d):
    """io_fence as the C++ engine writes it (copied from a started C++ directory)."""
    shutil.copy(MAGIC_GOOD, os.path.join(d, "io_fence"))


def w(d, name, data):
    with open(os.path.join(d, name), "wb") as f:
        f.write(data)


CASES = {
    "empty_io_fence": lambda d: w(d, "io_fence", b""),
    "one_byte": lambda d: w(d, "io_fence", b"\x00"),
    "zeros12": lambda d: w(d, "io_fence", b"\x00" * 12),
    "good_plus_byte": lambda d: (good_fence(d), open(os.path.join(d, "io_fence"), "ab").write(b"\x00")),
    "good_bad_crc": lambda d: (good_fence(d), _flip(d, 11)),
    "good_bad_magic": lambda d: (good_fence(d), _flip(d, 0)),
    "io_fence_dir": lambda d: os.mkdir(os.path.join(d, "io_fence")),
    "io_fence_dangling_link": lambda d: os.symlink("/nonexistent/x", os.path.join(d, "io_fence")),
    "good_io_fence_only": good_fence,
    "empty_io_fence_and_lostfound": lambda d: (w(d, "io_fence", b""), os.mkdir(os.path.join(d, "lost+found"))),
    "empty_io_fence_unreadable": lambda d: (w(d, "io_fence", b"x"), os.chmod(os.path.join(d, "io_fence"), 0)),
    "empty_io_fence_empty_wal": lambda d: (w(d, "io_fence", b""), os.mkdir(os.path.join(d, "wal"))),
    "empty_io_fence_empty_s000": lambda d: (w(d, "io_fence", b""), os.makedirs(os.path.join(d, "wal", "s000"))),
    "good_io_fence_empty_s000": lambda d: (good_fence(d), os.makedirs(os.path.join(d, "wal", "s000"))),
}


def _flip(d, at):
    p = os.path.join(d, "io_fence")
    b = bytearray(open(p, "rb").read())
    b[at] ^= 0xFF
    open(p, "wb").write(bytes(b))


def listing(d):
    out = []
    for root, dirs, files in os.walk(d):
        dirs.sort()
        for f in sorted(files + [x for x in dirs if os.path.islink(os.path.join(root, x))]):
            p = os.path.join(root, f)
            out.append((os.path.relpath(p, d), os.path.getsize(p) if os.path.isfile(p) else -1))
        for x in dirs:
            out.append((os.path.relpath(os.path.join(root, x), d) + "/", 0))
    return sorted(out)


def run(binary, d, auth, extra=()):
    port, admin = ports.free_ports(2)
    args = [binary, "--shards", "1", "--objects", "1000", "--data-dir", d, "--port", str(port),
            "--admin-port", str(admin), *auth.args, *extra]
    p = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    started = False
    for line in p.stdout:
        if line.startswith("space uuid "):
            started = True
            p.send_signal(signal.SIGTERM)
            break
    try:
        _, err = p.communicate(timeout=30)
    except subprocess.TimeoutExpired:
        p.kill()
        _, err = p.communicate()
    last = err.strip().splitlines()[-1] if err.strip() else ""
    return {"started": started, "rc": p.returncode, "last": last.replace(d, "D")}


def main():
    global MAGIC_GOOD
    os.makedirs(WORK, exist_ok=True)
    auth = witness_state.Authority(BUILD, WORK)
    try:
        cxx = os.path.join(BUILD, "snc_server")
        seed = os.path.join(WORK, "seed")
        r = run(cxx, seed, auth)
        assert r["started"], r
        MAGIC_GOOD = os.path.join(WORK, "good_fence")
        shutil.copy(os.path.join(seed, "io_fence"), MAGIC_GOOD)
        results = {}
        for name, make in CASES.items():
            for flags in ((), ("--io-fence-adopt",)):
                key = name + ("+adopt" if flags else "")
                row = {}
                for ename, binary in [("cxx", cxx), *ENGINES]:
                    d = os.path.join(WORK, f"{ename}-{key}")
                    os.makedirs(d)
                    make(d)
                    r = run(binary, d, auth, flags)
                    try:
                        os.chmod(os.path.join(d, "io_fence"), 0o644)
                    except OSError:
                        pass
                    r["files"] = listing(d) if not r["started"] else "started"
                    row[ename] = r
                    shutil.rmtree(d)
                ref = row["cxx"]
                for ename, _ in ENGINES:
                    o = row[ename]
                    row[ename + "_same"] = (o["started"] == ref["started"] and o["rc"] == ref["rc"]
                                            and o["last"] == ref["last"] and o["files"] == ref["files"])
                results[key] = row
                print(key, {k: (v if isinstance(v, bool) else (v["started"], v["rc"], v["last"][:110]))
                            for k, v in row.items()}, flush=True)
        json.dump(results, open(os.path.join(WORK, "results.json"), "w"), indent=1)
    finally:
        auth.stop()


main()
