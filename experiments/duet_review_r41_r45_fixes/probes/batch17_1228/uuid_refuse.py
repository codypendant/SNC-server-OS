#!/usr/bin/env python3
"""Duet probe for PR 814: every way --space-uuid is refused, on one engine. Usage: uuid_refuse.py BUILD SERVER TAG
Prints per case: exit code, last stderr line, and every path created under the case's root."""
import os, subprocess, sys
sys.path.insert(0, "/tmp/duet814/wt/tests")
import witness_state  # noqa
from ports import free_ports  # noqa

BUILD, SERVER, TAG = sys.argv[1:4]
root = f"/tmp/duet814/uuid-{TAG}"
os.makedirs(root)
auth = witness_state.Authority(BUILD, root)
U = "4e" * 16


def tree(p):
    out = []
    for dp, dn, fn in os.walk(p):
        out += [os.path.relpath(os.path.join(dp, x), p) for x in dn + fn]
    return sorted(out)


def run(name, prep, extra, dirname="d"):
    case = f"{root}/{name}"
    os.makedirs(case)
    prep(case)
    before = tree(case)
    port, admin = free_ports(2)
    d = os.path.join(case, dirname)
    args = ["--shards", "1", "--port", str(port), "--admin-port", str(admin), *auth.args, *extra(d)]
    try:
        r = subprocess.run([SERVER, *args], capture_output=True, text=True, timeout=15)
        code, err = r.returncode, (r.stderr.strip().splitlines() or [""])[-1]
    except subprocess.TimeoutExpired as e:
        code, err = "STARTED(timeout 15s)", ""
        subprocess.run(["pkill", "-f", f"--port {port} "])
    after = tree(case)
    made = sorted(set(after) - set(before))
    print(f"{name}: exit {code} | {err[:160]} | made {made}", flush=True)


nothing = lambda c: None
withdir = lambda c: os.makedirs(f"{c}/d")
def junk(c):
    os.makedirs(f"{c}/d")
    open(f"{c}/d/stray", "w").write("x")
def isfile(c):
    open(f"{c}/d", "w").write("x")
def ro(c):
    os.makedirs(f"{c}/p")
    os.chmod(f"{c}/p", 0o555)

for bad in ["4e" * 15, "zz" * 16, "00" * 32, "00" * 16, "4E" * 16, "4e" * 17]:
    run(f"bad-{bad[:6]}-{len(bad)}", nothing, lambda d, b=bad: ["--data-dir", d, "--space-uuid", b])
run("missing", nothing, lambda d: ["--data-dir", d, "--space-uuid", U])
run("nested", nothing, lambda d: ["--data-dir", d, "--space-uuid", U], dirname="a/b/c")
run("empty-existing", withdir, lambda d: ["--data-dir", d, "--space-uuid", U])
run("junk-existing", junk, lambda d: ["--data-dir", d, "--space-uuid", U])
run("is-a-file", isfile, lambda d: ["--data-dir", d, "--space-uuid", U])
run("readonly-parent", ro, lambda d: ["--data-dir", d, "--space-uuid", U], dirname="p/q")
run("uuid-before-dir", nothing, lambda d: ["--space-uuid", U, "--data-dir", d])
run("uuid-no-datadir", nothing, lambda d: ["--space-uuid", U])
# An initialized directory: start once without, then with a mismatching / matching uuid.
case = f"{root}/init"
os.makedirs(case)
port, admin = free_ports(2)
p = subprocess.Popen([SERVER, "--shards", "1", "--port", str(port), "--admin-port", str(admin), *auth.args,
                      "--data-dir", f"{case}/d"], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
uuid = None
for line in p.stdout:
    if line.startswith("space uuid "):
        uuid = line.split()[2]
        break
p.terminate(); p.wait(30)
print("initialized uuid", uuid)
run("init-mismatch", lambda c: os.rename(f"{case}/d", f"{c}/d"), lambda d: ["--data-dir", d, "--space-uuid", U])
os.chmod(f"{root}/readonly-parent/p", 0o755)
auth.stop()
