#!/usr/bin/env python3
"""Duet probe for #774: kept admin connections on both engines, in memory. Usage: probe_keep.py BUILD RS WORK"""
import os, socket, subprocess, sys, time, signal, resource
BUILD, RS, WORK = sys.argv[1], sys.argv[2], sys.argv[3]
sys.argv = [sys.argv[0], BUILD]
sys.path.insert(0, "/tmp/duet774/w777/tests")
import witness_state, test_fail_closed as fc
from ports import free_ports
os.makedirs(WORK, exist_ok=True)
auth = witness_state.Authority(BUILD, WORK)

def start(binary, extra=(), nofile=None):
    (port,), (admin,) = free_ports(1), free_ports(1)
    pre = (lambda: resource.setrlimit(resource.RLIMIT_NOFILE, (nofile, nofile))) if nofile else None
    p = subprocess.Popen([binary, "--shards", "1", "--port", str(port), "--admin-port", str(admin), *auth.args, *extra],
                         stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, preexec_fn=pre)
    for line in p.stdout:
        if line.startswith("snc_server shards="):
            break
    fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin")
    return p, admin

def kept(admin, first=b"KEEP 1\n"):
    s = socket.create_connection(("127.0.0.1", admin), 10); s.sendall(first); return s, line(s)

def line(s, timeout=10):
    s.settimeout(timeout); got = b""
    try:
        while not got.endswith(b"\n") and (c := s.recv(1)): got += c
    except (ConnectionResetError, socket.timeout) as e:
        got += b"<" + type(e).__name__.encode() + b">"
    return got

def counts(admin):
    return {k: v for k, v in (x.split("=", 1) for x in fc.ask(admin, "HEALTH").split()) if k.startswith("adm_ke") or k in ("adm_timeouts", "adm_busy")}

def probes(binary):
    out = {}
    p, admin = start(binary)
    try:
        # line-length boundary on a kept connection (whole buffer incl "K 1 " prefix)
        for total in (65535, 65536, 65537):
            s, h = kept(admin)
            body = b"K 1 " + b"x" * (total - 4)
            s.sendall(body); time.sleep(0.1); s.sendall(b"\n")
            out[f"len{total}"] = line(s)[:40]; s.close()
        # one-shot line boundary
        for total in (65536, 65537):
            s = socket.create_connection(("127.0.0.1", admin), 10); s.sendall(b"x" * total); time.sleep(0.1); s.sendall(b"\n")
            out[f"oneshot{total}"] = line(s)[:40]; s.close()
        # seq of exactly 20 digits split: "K " + 20 digits with no space yet then space
        s, h = kept(admin); s.sendall(b"K " + b"1" * 20); time.sleep(0.1); s.sendall(b" HEALTH\n"); out["seq20split"] = line(s)[:30]; s.close()
        # "K" alone then rest
        s, h = kept(admin); s.sendall(b"K"); time.sleep(0.1); s.sendall(b" 5 HEALTH\n"); out["Ksplit"] = line(s)[:30]; s.close()
        # half-close after request: stray EOF
        s, h = kept(admin); s.sendall(b"K 1 HEALTH\n"); s.shutdown(socket.SHUT_WR); out["halfclose"] = line(s)[:30]; s.close()
        # idle timer resets on each request: request at 20 s, survives past 30 s from start
        s, h = kept(admin); time.sleep(20); s.sendall(b"K 1 HEALTH\n"); r1 = line(s)[:10]; time.sleep(15)
        s.sendall(b"K 2 HEALTH\n"); out["idle_reset"] = (r1, line(s)[:10]); s.close()
        # idle timer from the end of a reply: half line 400ms, then complete
        s, h = kept(admin); s.sendall(b"K 3 HEA"); time.sleep(0.4); s.sendall(b"LTH\n"); out["half400"] = line(s)[:10]; s.close()
        # KEEP 1 with CR
        s, h = kept(admin, b"KEEP 1\r\n"); out["keepCR"] = h; s.close()
        s, h = kept(admin, b"KEEP 1 \n"); out["keepSP"] = h; s.close()
        s, h = kept(admin, b"KEEP\n"); out["keepBare"] = h; s.close()
        # KEEP split over two sends
        s = socket.create_connection(("127.0.0.1", admin), 10); s.sendall(b"KEE"); time.sleep(0.1); s.sendall(b"P 1\n"); out["keepsplit"] = line(s); s.close()
        # K request after kept: lowercase k
        s, h = kept(admin); s.sendall(b"k 1 HEALTH\n"); out["lowerk"] = line(s)[:30]; s.close()
        # tab instead of space
        s, h = kept(admin); s.sendall(b"K\t1 HEALTH\n"); out["tab"] = line(s)[:30]; s.close()
        s, h = kept(admin); s.sendall(b"K 1\tHEALTH\n"); out["tab2"] = line(s)[:30]; s.close()
        # CRLF request
        s, h = kept(admin); s.sendall(b"K 1 HEALTH\r\n"); out["crlf"] = line(s)[:30]; s.close()
        # 2 PROMOTE / AUDIT / GAUGES on kept
        s, h = kept(admin)
        for i, q in enumerate([b"GAUGES", b"AUDIT", b"STATUS", b"RESOURCES", b"DEBUG STALL 0 1", b"PROMOTE"]):
            s.sendall(b"K %d " % i + q + b"\n"); out["v_" + q.decode()] = line(s)[:24]
        s.close()
        time.sleep(0.3)
        out["counts"] = counts(admin)
    finally:
        p.kill(); p.wait()
    # nofile edge cases for the cap
    for nofile in (20, 15):
        p, admin = start(binary, nofile=nofile)
        try:
            ks = [kept(admin) for _ in range(4)]
            out[f"nofile{nofile}_hellos"] = [h for _, h in ks]
            time.sleep(0.2); out[f"nofile{nofile}_counts"] = counts(admin)
        finally:
            p.kill(); p.wait()
    return out

if __name__ == "__main__":
    try:
        r = {eng: probes(b) for eng, b in (("cxx", f"{BUILD}/snc_server"), ("rs", RS))}
        for k in r["cxx"]:
            same = r["cxx"][k] == r["rs"].get(k)
            print("SAME" if same else "DIFF", k, "cxx:", r["cxx"][k], "rs:", r["rs"].get(k), flush=True)
    finally:
        auth.stop()
