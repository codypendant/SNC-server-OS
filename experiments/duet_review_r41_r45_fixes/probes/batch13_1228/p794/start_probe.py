#!/usr/bin/env python3
"""Duet probe for PR #794: start messages of both engines, line by line, normalised."""
import os, re, shutil, signal, socket, subprocess, sys, tempfile, difflib
sys.path.insert(0, "/tmp/duet794/wt/tests")
BUILD = "/tmp/duet794/build"
import witness_state, ports
import test_fail_closed as fc
ENG = {"C": f"{BUILD}/snc_server", "R": "/tmp/duet794/target/release/snc_rs_server"}
work = tempfile.mkdtemp(prefix="s794-", dir="/tmp/duet794")
auth = witness_state.Authority(BUILD, work)

def norm(t, port, admin, d):
    t = t.replace(d, "<D>")
    t = re.sub(r"\b[0-9a-f]{32}\b", "<UUID>", t)
    for p in sorted({port + i for i in range(4)} | {admin}, reverse=True):
        t = t.replace(str(p), f"<P+{p - port}>" if p != admin else "<ADMIN>")
    t = re.sub(r"at \d+ and \d+", "at N and N", t)
    t = re.sub(r"pid \d+", "pid N", t)
    return t

def run(eng, extra, d=None, stop=True, port=None, admin=None):
    port = port or ports.free_ports(1, 4)[0]
    admin = admin or ports.free_ports(1)[0]
    args = [ENG[eng], "--port", str(port), "--admin-port", str(admin), *auth.args, *extra]
    if d: args += ["--data-dir", d]
    p = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    out = ""
    if stop:
        for line in p.stdout:
            out += line
            if line.startswith("space uuid ") or line.startswith("snc_server shards=") and not d:
                break
        fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin")
        p.send_signal(signal.SIGTERM)
    o, e = p.communicate(timeout=30)
    return p.returncode, norm(out + o, port, admin, d or "@@"), norm(e, port, admin, d or "@@")

res = []
def cmp(name, c, r):
    same = c == r
    res.append(name)
    print(f"== {name}: {'SAME' if same else 'DIFFER'} (rc C={c[0]} R={r[0]})")
    if not same:
        for i, (a, b) in enumerate(zip(c[1:], r[1:])):
            if a != b:
                print(f"  {'stdout' if i == 0 else 'stderr'} diff (- C, + R):")
                for l in difflib.unified_diff(a.splitlines(), b.splitlines(), lineterm="", n=0):
                    if not l.startswith(("---", "+++", "@@")): print("   ", l)
try:
    for n in (1, 2, 4):
        for durable in (True, False):
            got = {}
            for e in "CR":
                d = f"{work}/d{e}{n}" if durable else None
                got[e] = run(e, ["--shards", str(n)], d)
                if durable:  # second start of the same directory
                    got[e + "2"] = run(e, ["--shards", str(n)], d)
            cmp(f"shards={n} {'durable first start' if durable else 'in memory'}", got["C"], got["R"])
            if durable: cmp(f"shards={n} durable restart", got["C2"], got["R2"])
    # admin port taken
    s = socket.socket(); s.bind(("127.0.0.1", 0)); s.listen(); taken = s.getsockname()[1]
    got = {e: run(e, ["--shards", "1"], f"{work}/adm{e}", stop=False, admin=taken) for e in "CR"}
    got = {e: (g[0], g[1], g[2].replace(str(taken), "<TAKEN>")) for e, g in got.items()}
    cmp("admin port taken", got["C"], got["R"])
    # client port taken
    got = {e: run(e, ["--shards", "1"], f"{work}/cli{e}", stop=False, port=taken) for e in "CR"}
    got = {e: (g[0], g[1], g[2].replace(str(taken), "<TAKEN>")) for e, g in got.items()}
    cmp("client port taken (known: C aborts)", got["C"], got["R"])
    s.close()
    # host that is not local
    got = {e: run(e, ["--shards", "1", "--host", "192.0.2.1", "--tls-dir", "/nonexistent"], None, stop=False) for e in "CR"}
    cmp("--host 192.0.2.1 (not local) with --tls-dir", got["C"], got["R"])
    # no --port: 7400
    for e in "CR":
        args = [ENG[e], "--shards", "2", "--host", "127.0.0.3", *auth.args]
        p = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        line = p.stdout.readline()
        p.send_signal(signal.SIGTERM); o, er = p.communicate(timeout=30)
        print(f"== no --port {e}: rc={p.returncode} first line: {line.strip()[:80]}")
    # --cpus 257
    for e in "CR":
        r = subprocess.run([ENG[e], "--data-dir", f"{work}/cpus", "--cpus", ",".join(["0"] * 257), *auth.args], capture_output=True, text=True, timeout=30)
        print(f"== --cpus x257 {e}: rc={r.returncode} {r.stderr.strip()!r} dir_exists={os.path.exists(f'{work}/cpus')}")
    for e in "CR":
        r = subprocess.run([ENG[e], "--data-dir", f"{work}/cpus", "--cpus", ",".join(["0"] * 256), "--port", "1", *auth.args], capture_output=True, text=True, timeout=30)
        print(f"== --cpus x256 {e}: rc={r.returncode} {r.stderr.strip()[-160:]!r}")
finally:
    auth.stop()
    shutil.rmtree(work)
