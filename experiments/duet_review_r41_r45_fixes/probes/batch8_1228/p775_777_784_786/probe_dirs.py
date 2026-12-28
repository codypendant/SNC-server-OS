#!/usr/bin/env python3
"""Duet probe: same damaged dirs / command lines on snc_server and snc_rs_server. Usage: probe_dirs.py BUILD RS WORK"""
import os, shutil, signal, subprocess, sys, time, hashlib, json
BUILD, RS, WORK = sys.argv[1], sys.argv[2], sys.argv[3]
sys.argv = [sys.argv[0], BUILD]
sys.path.insert(0, os.environ.get("TESTS", "/tmp/duet775b/w784/tests"))
import witness_state, test_fail_closed as fc
from ports import free_ports
CXX = f"{BUILD}/snc_server"
os.makedirs(WORK, exist_ok=True)
auth = witness_state.Authority(BUILD, WORK)
(port,), = [free_ports(1)]
ARGS = ["--shards", "1", "--port", str(port), *auth.args]

def listing(d):
    out = []
    if not os.path.isdir(d):
        return out
    for root, dirs, files in os.walk(d):
        dirs.sort()
        for f in sorted(files + [x for x in dirs if os.path.islink(os.path.join(root, x))]):
            p = os.path.join(root, f)
            try:
                h = hashlib.sha256(open(p, "rb").read()).hexdigest()[:12] if os.path.isfile(p) else "-"
            except OSError as e:
                h = str(e)
            out.append((os.path.relpath(p, d), h))
    return out

def run(binary, args, d, timeout=10, stop=True):
    """('started', stderr) or (returncode, stderr)."""
    errf = open(f"{WORK}/err.txt", "w+")
    p = subprocess.Popen([binary, *args], stdout=subprocess.PIPE, stderr=errf, text=True)
    started = False
    end = time.time() + timeout
    import select
    buf = ""
    while time.time() < end:
        r, _, _ = select.select([p.stdout], [], [], 0.2)
        if r:
            line = p.stdout.readline()
            if not line:
                break
            buf += line
            if line.startswith("space uuid"):
                started = True
                break
        if p.poll() is not None:
            break
    if started:
        time.sleep(0.3)
        p.send_signal(signal.SIGTERM)
        try:
            p.wait(10)
        except subprocess.TimeoutExpired:
            p.kill(); p.wait()
        code = "started"
    else:
        try:
            p.wait(max(0.1, end - time.time()))
            code = p.returncode
        except subprocess.TimeoutExpired:
            p.kill(); p.wait(); code = "HUNG"
    errf.seek(0)
    err = errf.read()
    errf.close()
    return code, err

def base_dir(binary, name):
    b = f"{WORK}/{name}"
    shutil.rmtree(b, ignore_errors=True)
    for _ in range(3):
        p = subprocess.Popen([binary, *ARGS, "--data-dir", b], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        for line in p.stdout:
            if line.startswith("space uuid"):
                break
        fc.wait(lambda: fc.ask_port(port) if hasattr(fc, "ask_port") else True, "port") if False else time.sleep(0.5)
        for _ in range(5):
            fc.create_here(port)
        p.kill(); p.wait()
    return b

def norm(s, d):
    return s.replace(d, "D")

results = []
BASES = {}
def case(name, damage, extra=(), base=None, both_from=None):
    row = {"case": name}
    for eng, binary in (("cxx", CXX), ("rs", RS)):
        d = f"{WORK}/d_{eng}"
        shutil.rmtree(d, ignore_errors=True)
        if os.path.islink(d) or os.path.isfile(d):
            os.unlink(d)
        if base:
            shutil.copytree(BASES[eng] if base == "own" else base, d, symlinks=True)
        damage(d)
        before = listing(d)
        code, err = run(binary, [*ARGS, "--data-dir", d, *extra], d)
        after = listing(d)
        lines = [l for l in err.splitlines() if l.strip()]
        changed = sorted(set(after) ^ set(before))
        row[eng] = {"code": code, "last": norm(lines[-1], d) if lines else "", "all": [norm(l, d) for l in lines][-3:],
                    "changed": [norm(str(c), d) for c in changed]}
    same = row["cxx"]["code"] == row["rs"]["code"] and row["cxx"]["last"] == row["rs"]["last"]
    row["same"] = same
    results.append(row)
    print(("SAME " if same else "DIFF ") + name, json.dumps({k: row[k] for k in ("cxx", "rs")}), flush=True)

def ow(p, at, data):
    with open(p, "r+b") as f:
        f.seek(at); f.write(data)

def segs(d):
    return sorted(n for n in os.listdir(f"{d}/wal/s000") if n.endswith(".wal"))

if __name__ == "__main__":
    which = os.environ.get("PROBE", "all")
    try:
        cbase = base_dir(CXX, "base_cxx")
        rbase = base_dir(RS, "base_rs")
        BASES.update(cxx=cbase, rs=rbase)
        print("cxx base:", sorted(os.listdir(cbase)), "rs base:", sorted(os.listdir(rbase)), flush=True)
        if which in ("all", "775"):
            def as_file(d): shutil.rmtree(d, ignore_errors=True); open(d, "w").close()
            case("datadir-is-file", as_file)
            def symlinked(d):
                shutil.copytree(cbase, d + ".real"); os.symlink(d + ".real", d)
            # note: listing of the link target not compared
            def symlinked2(d):
                shutil.rmtree(d + ".real", ignore_errors=True)
                shutil.copytree(BASES["cxx" if d.endswith("cxx") else "rs"], d + ".real"); os.symlink(d + ".real", d)
            case("datadir-is-symlink-to-valid", symlinked2)
            case("parent-missing", lambda d: None, extra=())  # d removed: plain fresh
            def rmrole_dir(d): os.unlink(f"{d}/role"); os.mkdir(f"{d}/role")
            case("role-is-dir", rmrole_dir, base="own")
            def role_link(d): os.rename(f"{d}/role", f"{d}/role.real"); os.symlink(f"{d}/role.real", f"{d}/role")
            case("role-is-symlink", role_link, base="own")
            case("role-no-newline", lambda d: open(f"{d}/role", "wb").write(b"primary"), base="own")
            case("role-non-utf8", lambda d: open(f"{d}/role", "wb").write(b"\xff\xfe\n"), base="own")
            case("role-empty", lambda d: open(f"{d}/role", "wb").close(), base="own")
            def fence_dir(d): os.unlink(f"{d}/io_fence"); os.mkdir(f"{d}/io_fence")
            case("io_fence-is-dir", fence_dir, base="own")
            def fence_link(d): os.rename(f"{d}/io_fence", f"{d}/fence.real"); os.symlink(f"{d}/fence.real", f"{d}/io_fence")
            case("io_fence-is-symlink", fence_link, base="own")
            case("io_fence-short", lambda d: os.truncate(f"{d}/io_fence", 4), base="own")
            case("junk-in-root", lambda d: open(f"{d}/junk", "w").close(), base="own")
            case("junkdir-in-root", lambda d: os.mkdir(f"{d}/junkdir"), base="own")
            def wal_link(d): os.rename(f"{d}/wal", f"{d}/wal.real"); os.symlink(f"{d}/wal.real", f"{d}/wal")
            case("wal-is-symlink", wal_link, base="own")
            def s0_link(d): os.rename(f"{d}/wal/s000", f"{d}/s000.real"); os.symlink(f"{d}/s000.real", f"{d}/wal/s000")
            case("s000-is-symlink", s0_link, base="own")
            case("wal-s001-extra-empty", lambda d: os.mkdir(f"{d}/wal/s001"), base="own")
            case("wal-s1-name", lambda d: os.mkdir(f"{d}/wal/s1"), base="own")
            case("wal-s0000-name", lambda d: os.mkdir(f"{d}/wal/s0000"), base="own")
            case("shards-2-on-1-shard-dir", lambda d: None, extra=("--shards", "2"), base="own")
            case("spare-nonzero", lambda d: open(f"{d}/wal/s000/spare.tmp", "wb").write(b"\1" * 4096), base="own")
            case("spare-zero", lambda d: open(f"{d}/wal/s000/spare.tmp", "wb").write(b"\0" * 4096), base="own")
            case("seg-upper-hex", lambda d: os.rename(f"{d}/wal/s000/{segs(d)[0]}", f"{d}/wal/s000/{segs(d)[0].upper()}"), base="own")
            case("subdir-in-s000", lambda d: os.mkdir(f"{d}/wal/s000/sub"), base="own")
            case("wal-is-file", lambda d: (shutil.rmtree(f"{d}/wal"), open(f"{d}/wal", "w").close()), base="own")
            case("wal-missing", lambda d: shutil.rmtree(f"{d}/wal"), base="own")
            case("both-superblocks-missing", lambda d: (os.unlink(f"{d}/superblock.a"), os.unlink(f"{d}/superblock.b")), base="own")
            def sb_link(d): os.rename(f"{d}/superblock.a", f"{d}/sb.real"); os.symlink(f"{d}/sb.real", f"{d}/superblock.a")
            case("superblock-a-symlink", sb_link, base="own")
            case("lost+found-and-junk", lambda d: (os.makedirs(f"{d}/lost+found"), open(f"{d}/junk", "w").close()))
            case("lost+found-is-file", lambda d: (os.makedirs(d), open(f"{d}/lost+found", "w").close()))
            case("lost+found-nonempty", lambda d: (os.makedirs(f"{d}/lost+found"), open(f"{d}/lost+found/x", "w").close()))
            case("torn-tail-last-seg", lambda d: os.truncate(f"{d}/wal/s000/{segs(d)[-1]}", os.path.getsize(f"{d}/wal/s000/{segs(d)[-1]}") - 100), base="own")
            case("last-seg-header-zero-rest-data", lambda d: ow(f"{d}/wal/s000/{segs(d)[-1]}", 0, bytes(64)), base="own")
            case("rs-base-role-standby", lambda d: open(f"{d}/role", "wb").write(b"standby\n"), base=rbase)
            case("rs-base-io_fence-missing", lambda d: os.unlink(f"{d}/io_fence"), base=rbase)
            case("bad-flag", lambda d: None, extra=("--bogus",))
            case("shards-0", lambda d: None, extra=("--shards", "0"))
            case("shards-x", lambda d: None, extra=("--shards", "x"))
            case("port-70000", lambda d: None, extra=("--port", "70000"))
            case("dup-data-dir-missing-value", lambda d: None, extra=("--data-dir",))

        if which in ("all", "new"):
            # Duet batch 0028: new cases at the 775/777/784 heads
            def role_link_primary_elsewhere(d):
                open(f"{d}.rolefile", "wb").write(b"primary\n"); os.unlink(f"{d}/role"); os.symlink(f"{d}.rolefile", f"{d}/role")
            case("role-symlink-outside", role_link_primary_elsewhere, base="own")
            case("role-dangling-symlink", lambda d: (os.unlink(f"{d}/role"), os.symlink(f"{d}/nowhere", f"{d}/role")), base="own")
            case("role-primary-plus-junk", lambda d: open(f"{d}/role", "wb").write(b"primary\n" + b"x" * 40), base="own")
            case("role-primary-pad-after-32", lambda d: open(f"{d}/role", "wb").write(b"primary\n" + b"\0" * 100), base="own")
            case("rsbase-wal-s001-extra-empty", lambda d: os.mkdir(f"{d}/wal/s001"), base=rbase)
            case("rsbase-wal-s001-spare-only", lambda d: (os.mkdir(f"{d}/wal/s001"), open(f"{d}/wal/s001/spare.tmp", "wb").write(b"\0" * 4096)), base=rbase)
            case("rsbase-wal-s003-extra-empty", lambda d: os.mkdir(f"{d}/wal/s003"), base=rbase)
            case("rsbase-io_fence-missing-sb-missing", lambda d: (os.unlink(f"{d}/io_fence"), os.unlink(f"{d}/superblock.a"), os.unlink(f"{d}/superblock.b")), base=rbase)
            case("fence-missing-role-dir", lambda d: (os.unlink(f"{d}/io_fence"), os.unlink(f"{d}/role"), os.mkdir(f"{d}/role")), base="own")
            case("fence-missing-wal-junk", lambda d: (os.unlink(f"{d}/io_fence"), os.mkdir(f"{d}/wal/x")), base="own")
            case("fence-damaged-sb-missing", lambda d: (ow(f"{d}/io_fence", 3, b"\xff"), os.unlink(f"{d}/superblock.a"), os.unlink(f"{d}/superblock.b")), base="own")
            case("fence-missing-subdir-in-s000", lambda d: (os.unlink(f"{d}/io_fence"), os.mkdir(f"{d}/wal/s000/sub")), base="own")
            case("fresh-dir-with-damaged-fence", lambda d: (os.makedirs(d), open(f"{d}/io_fence", "wb").write(b"junk")))
            case("fresh-dir-with-good-fence-only", lambda d: (os.makedirs(d), shutil.copy(f"{BASES['cxx']}/io_fence", f"{d}/io_fence")))
            case("fresh-wal-s000-empty-no-fence", lambda d: os.makedirs(f"{d}/wal/s000"))
            case("fresh-wal-s000-spare-no-fence", lambda d: (os.makedirs(f"{d}/wal/s000"), open(f"{d}/wal/s000/spare.tmp", "wb").write(b"\0" * 4096)))
        if which in ("all", "777"):
            nof = lambda d: os.unlink(f"{d}/io_fence")
            A = ("--io-fence-adopt",)
            case("adopt-unfenced-cxxdir", nof, A, base="own")
            case("adopt-unfenced-rsdir", nof, A, base=rbase)
            case("noadopt-unfenced-cxxdir", nof, (), base="own")
            case("adopt-fenced", lambda d: None, A, base="own")
            case("adopt-damaged-fence", lambda d: ow(f"{d}/io_fence", 3, b"\xff"), A, base="own")
            case("adopt-fence-dir", lambda d: (os.unlink(f"{d}/io_fence"), os.mkdir(f"{d}/io_fence")), A, base="own")
            case("adopt-fresh-dir", lambda d: None, A)
            case("adopt-unfenced-role-missing", lambda d: (nof(d), os.unlink(f"{d}/role")), A, base="own")
            case("adopt-unfenced-role-standby", lambda d: (nof(d), open(f"{d}/role", "wb").write(b"standby\n")), A, base="own")
            case("adopt-unfenced-bad-seg-header", lambda d: (nof(d), ow(f"{d}/wal/s000/{segs(d)[-1]}", 2, b"\xff")), A, base="own")
            case("adopt-unfenced-gap", lambda d: (nof(d), os.unlink(f"{d}/wal/s000/{segs(d)[1]}")), A, base="own")
            case("adopt-unfenced-tmp-left", lambda d: (os.rename(f"{d}/io_fence", f"{d}/io_fence.tmp")), A, base="own")
            case("noadopt-unfenced-tmp-left", lambda d: (os.rename(f"{d}/io_fence", f"{d}/io_fence.tmp")), (), base="own")
            case("adopt-unfenced-no-segments", lambda d: (nof(d), [os.unlink(f"{d}/wal/s000/{s}") for s in segs(d)]), A, base="own")
            case("noadopt-unfenced-no-segments", lambda d: (nof(d), [os.unlink(f"{d}/wal/s000/{s}") for s in segs(d)]), (), base="own")
            case("adopt-unfenced-no-superblocks", lambda d: (nof(d), os.unlink(f"{d}/superblock.a"), os.unlink(f"{d}/superblock.b")), A, base="own")
            case("noadopt-unfenced-no-superblocks", lambda d: (nof(d), os.unlink(f"{d}/superblock.a"), os.unlink(f"{d}/superblock.b")), (), base="own")
            case("adopt-unfenced-other-authority", nof, ("--io-fence-adopt",), base="own")
            case("adopt-unfenced-shards2", nof, ("--io-fence-adopt", "--shards", "2"), base="own")
            case("adopt-unfenced-ckpt-files", lambda d: (nof(d), [os.unlink(f"{d}/wal/s000/{s}") for s in segs(d)], os.makedirs(f"{d}/ckpt/c1"), open(f"{d}/ckpt/c1/x", "w").close()), A, base="own")
            case("noadopt-unfenced-ckpt-files", lambda d: (nof(d), [os.unlink(f"{d}/wal/s000/{s}") for s in segs(d)], os.makedirs(f"{d}/ckpt/c1"), open(f"{d}/ckpt/c1/x", "w").close()), (), base="own")
            for eng, binary in (("cxx", CXX), ("rs", RS)):
                print("INMEM-ADOPT", eng, run(binary, [*ARGS, "--io-fence-adopt"], "/nonexistent"), flush=True)
            # twice: adopt then restart without flag
            for eng, binary in (("cxx", CXX), ("rs", RS)):
                d = f"{WORK}/twice_{eng}"; shutil.rmtree(d, ignore_errors=True); shutil.copytree(BASES[eng], d); os.unlink(f"{d}/io_fence")
                r1 = run(binary, [*ARGS, "--data-dir", d, "--io-fence-adopt"], d)
                r2 = run(binary, [*ARGS, "--data-dir", d], d)
                r3 = run(binary, [*ARGS, "--data-dir", d, "--io-fence-adopt"], d)
                print("TWICE", eng, r1[0], r2[0], r3[0], "adopt-msg-on-3rd:", "operator confirmed" in r3[1], flush=True)
                shutil.rmtree(d)
    finally:
        json.dump(results, open(f"{WORK}/results_{which}.json", "w"), indent=1)
        auth.stop()
