"""How long clients wait while checkpoints run. For each engine and case: a fresh directory, OBJECTS accounts, RATE
operations a second for SECONDS (half reads, half deposits, each at its own time), and what the server says after it.
Usage: lat.py CXX_BUILD ROUNDS OBJECTS RATE SECONDS NAME=SERVER..."""
import os, re, shutil, socket, subprocess, sys, tempfile, time
B, ROUNDS, OBJ, RATE, SECS = sys.argv[1], *map(int, sys.argv[2:6])
ENGINES = [a.split("=", 1) for a in sys.argv[6:]]
sys.path.insert(0, os.environ["SNC_TESTS"])
import witness_state
from ports import free_ports
CASES = {"none": [], "ckpt": ["--checkpoint-s", "1"], "unpaced": ["--checkpoint-s", "1", "--ckpt-pacing", "off"]}
if os.environ.get("CASES"): CASES = {k: CASES[k] for k in os.environ["CASES"].split(",")}

def ask(port, line):
    with socket.create_connection(("127.0.0.1", port), 5) as s:
        s.sendall(line.encode() + b"\n")
        b = b""
        while not b.endswith(b"\n"): b += s.recv(1 << 16)
    return dict(kv.split("=", 1) for kv in b.decode().split() if "=" in kv)

def run(name, server, case, auth):
    d = tempfile.mkdtemp(prefix="snc-lat-", dir=os.environ.get("AT", "/var/tmp"))
    port = free_ports(1, span=4)
    port = port[0] if isinstance(port, (list, tuple)) else port
    p = subprocess.Popen([server, "--shards", "2", "--cpus", "0,1", "--port", str(port), "--admin-port", str(port + 3),
                          "--data-dir", d + "/d", *CASES[case], *auth.args], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    try:
        for _ in range(200):
            try: ask(port + 3, "HEALTH"); break
            except OSError: time.sleep(0.05)
        r = subprocess.run(["taskset", "-c", "2,3", f"{B}/net_bench", "--port", str(port), "--threads", "2", "--depth", "64",
                            "--objects", str(OBJ), "--rate", str(RATE), "--warmup", "2", "--seconds", str(SECS),
                            "--mix", "read=50,deposit=50"], capture_output=True, text=True, timeout=300)
        assert r.returncode == 0, r.stdout + r.stderr
        lat = re.search(r"deposit latency ns +n (\d+) +p50 (\d+) +p95 (\d+) +p99 (\d+) +p99.9 (\d+) +max (\d+)", r.stdout)
        assert lat, r.stdout
        g = ask(port + 3, "GAUGES")
        us = [int(x) // 1000 for x in lat.groups()[1:]]
        two = lambda k: "/".join(g[f"s{s}.{k}"] for s in range(2))
        print(f"{name:8} {case:8} deposits us p50 {us[0]:6} p95 {us[1]:6} p99 {us[2]:6} p99.9 {us[3]:6} max {us[4]:7}  "
              f"ckpts {g['ckpt_done']:>3} last_ms {g['ckpt_last_ms']:>5} step_max_us "
              f"{'/'.join(str(int(g[f's{s}.ckpt_step_max_ns']) // 1000) for s in range(2))} walk_steps {two('ckpt_walk_steps')} "
              f"objects {two('ckpt_objects')} walk_us {two('ckpt_last_walk_us')}", flush=True)
    finally:
        p.kill(); p.wait(); shutil.rmtree(d, ignore_errors=True)

work = tempfile.mkdtemp(prefix="snc-lat-auth-")
auth = witness_state.Authority(B, work)
try:
    for r in range(ROUNDS):
        for case in CASES:
            for name, server in (ENGINES if r % 2 == 0 else ENGINES[::-1]):
                run(name, server, case, auth)
finally:
    auth.stop(); shutil.rmtree(work, ignore_errors=True)
