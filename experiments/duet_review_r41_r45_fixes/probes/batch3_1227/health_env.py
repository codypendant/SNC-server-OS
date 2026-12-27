#!/usr/bin/env python3
"""Duet probe: HEALTH keys and env-var handling, C++ snc_server vs snc_rs_server, same flags.
Usage: health_env.py REPO BUILD RUST_BIN WORK"""
import os, signal, subprocess, sys, time, socket
repo, build, rust, work = sys.argv[1:5]
sys.path.insert(0, os.path.join(repo, "tests"))
import witness_state
from ports import free_ports

def ask(port, line):
    with socket.create_connection(("127.0.0.1", port), 5) as s:
        s.sendall(line.encode() + b"\n")
        out = b""
        while not out.endswith(b"\n"):
            c = s.recv(65536)
            if not c: break
            out += c
    return out.decode().strip()

def start(binary, d, auth, env=None):
    port, admin = free_ports(2)
    p = subprocess.Popen([binary, "--shards", "1", "--data-dir", d, "--port", str(port), "--admin-port", str(admin),
                          *auth.args], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                         env={**os.environ, **(env or {})})
    t = time.time()
    while time.time() - t < 15:
        if p.poll() is not None:
            return p, None, p.stderr.read()
        try:
            ask(admin, "HEALTH"); return p, admin, ""
        except OSError:
            time.sleep(0.05)
    return p, None, "timeout"

def stop(p):
    p.send_signal(signal.SIGTERM); p.wait(30)

os.makedirs(work, exist_ok=True)
auth = witness_state.Authority(build, work)
try:
    keys = {}
    for name, b in [("cxx", os.path.join(build, "snc_server")), ("rust", rust)]:
        p, admin, err = start(b, os.path.join(work, name), auth)
        assert admin, (name, err)
        h = ask(admin, "HEALTH"); s = ask(admin, "STATUS")
        keys[name] = ([kv.split("=")[0] for kv in h.split()], [kv.split("=")[0] for kv in s.split()])
        print(f"{name} HEALTH: {h}")
        stop(p)
    hc, hr = keys["cxx"][0], keys["rust"][0]
    print(f"HEALTH keys: cxx {len(hc)}, rust {len(hr)}; missing on rust ({len(set(hc)-set(hr))}): {sorted(set(hc)-set(hr))}")
    print(f"HEALTH keys rust has, cxx lacks: {sorted(set(hr)-set(hc))}")
    sc, sr = keys["cxx"][1], keys["rust"][1]
    print(f"STATUS keys missing on rust: {sorted(set(sc)-set(sr))}")
    for var, val in [("SNC_HA_KEEP", "1"), ("SNC_HA_KEEP", "0"), ("SNC_HA_KEEP", "")]:
        for name, b in [("cxx", os.path.join(build, "snc_server")), ("rust", rust)]:
            d = os.path.join(work, f"env-{name}-{var}-{val or 'empty'}")
            p, admin, err = start(b, d, auth, {var: val})
            res = "started" if admin else f"refused: {err.strip().splitlines()[-1] if err.strip() else err}"
            if admin: stop(p)
            print(f"{var}={val!r} {name}: {res}")
finally:
    auth.stop()
