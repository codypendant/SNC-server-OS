import os, socket, subprocess, sys, time, shutil
CXX = "/tmp/duet783/b780/snc_witness"
RS = "/tmp/duet783/t780/release/snc_rs_witness"
WORK = "/tmp/duet783/probework"
def free():
    s = socket.socket(); s.bind(("127.0.0.1", 0)); p = s.getsockname()[1]; s.close(); return p
def ask(port, line, t=5):
    try:
        s = socket.create_connection(("127.0.0.1", port), t); s.settimeout(t)
        s.sendall(line.encode() + b"\n"); buf = b""
        while not buf.endswith(b"\n"):
            d = s.recv(4096)
            if not d: break
            buf += d
        s.close(); return buf.decode(errors="replace").strip()
    except Exception as e:
        return f"<{type(e).__name__}>"
def start(binary, state, new=True):
    port = free()
    args = [binary, "--port", str(port), "--host", "127.0.0.1", "--id", "0", "--peers", f"127.0.0.1:{port}",
            "--state", state, "--debug", "1"] + (["--new-state", "1"] if new else [])
    p = subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    end = time.time() + 5
    while time.time() < end:
        if p.poll() is not None:
            return p, port, p.stderr.read().decode(errors="replace").strip()
        if not ask(port, "READ up", 0.5).startswith("<"):
            return p, port, None
        time.sleep(0.05)
    return p, port, "timeout"
def stop(p):
    if p.poll() is None: p.kill(); p.wait()
REQS = [
 "PLACEMENT INIT body0",
 "PLACEMENT CAS 000000000000000000001 body1",            # 21 digits = 1
 "PLACEMENT CAS 0000000000000000000000000000002 body2",  # 31 digits = 2
 "PLACEMENT CAS 18446744073709551616 bodyX",             # 2^64
 "PLACEMENT CAS 99999999999999999999999 bodyX",          # 23 real digits
 "PLACEMENT CAS 18446744073709551615 bodyX",             # 2^64-1
 "PLACEMENT CAS -1 bodyX",
 "PLACEMENT CAS +3 bodyX",
 "PLACEMENT CAS 0000000000000000000000 bodyX",           # 22 zeros = 0
 "PLACEMENT CAS 3 body3",
 "PLACEMENT GET",
 "PREPARE m 000000000000000000001 0000000000000000000005 000000000000000000000 -",
 "ACCEPT m 1 00000000000000000000007 000000000000000000001 v1",
 "PREPARE m 2 0000000000000000000000000009 1 v1",
 "ACCEPT m 2 18446744073709551616 2 x",
 "ACCEPT m 2 99999999999999999999999 2 x",
 "PREPARE m 2 18446744073709551616 1 v1",
 "PREPARE m 2 -1 1 v1",
 "ACCEPT m 2 0000000000000000000000009 2 v2",
 "COMMIT m 0000000000000000000002 v2",
 "READ m",
 "COMMIT m 18446744073709551616 v3",
 "COMMIT m 99999999999999999999999 v3",
 "READ m",
 "LEASES TAKE 0000000000000000000000001",
 "LEASES TAKE 18446744073709551617",
 "DEBUG SET-COUNTER 000000000000000000000000042",
 "DEBUG NEXT-BALLOT",
]
def run_reqs(binary, tag):
    d = f"{WORK}/{tag}"; shutil.rmtree(d, ignore_errors=True); os.makedirs(d)
    p, port, err = start(binary, f"{d}/state")
    assert err is None, err
    out = [ask(port, r) for r in REQS]
    stop(p)
    return out, open(f"{d}/state").read()
def state_case(binary, tag, text):
    d = f"{WORK}/{tag}"; shutil.rmtree(d, ignore_errors=True); os.makedirs(d)
    open(f"{d}/state", "w").write(text)
    p, port, err = start(binary, f"{d}/state", new=False)
    r = "started" if err is None else f"exit {p.returncode}: {err[:200]}"
    if err is None:
        r += " READ m -> " + ask(port, "READ m"); stop(p)
    return r
c, cs = run_reqs(CXX, "rq-c"); r, rs = run_reqs(RS, "rq-r")
same_all = True
for q, a, b in zip(REQS, c, r):
    same = a == b or (q.startswith("DEBUG NEXT") and a.split()[0] == b.split()[0])
    same_all &= same
    print(f"{'SAME' if same else 'DIFF'} | {q}\n   C++: {a}\n   Rust: {b}")
print("state files equal:", cs == rs)
if cs != rs: print("C++ state:\n" + cs + "\nRust state:\n" + rs)
base = "chosen m 1 v1\nopen m 2\npromised m 5\naccepted m 5 1 v1\n"
cases = {
 "baseline": base,
 "open_21_zero_padded": base.replace("open m 2", "open m 000000000000000000002"),
 "promised_21_zero_padded": base.replace("promised m 5", "promised m 000000000000000000005"),
 "chosen_ver_21_zero_padded": base.replace("chosen m 1 v1", "chosen m 000000000000000000001 v1"),
 "accepted_ballot_21_zero_padded": base.replace("accepted m 5 1", "accepted m 000000000000000000005 1"),
 "accepted_ver_21_zero_padded": base.replace("accepted m 5 1", "accepted m 5 000000000000000000001"),
 "open_20_zero_padded": base.replace("open m 2", "open m 00000000000000000002"),
 "open_21_nonzero": base.replace("open m 2", "open m 100000000000000000002"),
 "promised_2^64": base.replace("promised m 5", "promised m 18446744073709551616"),
 "chosen_ver_23_nonzero": base.replace("chosen m 1 v1", "chosen m 99999999999999999999999 v1"),
 "accepted_ballot_21_nonzero": base.replace("accepted m 5 1", "accepted m 100000000000000000005 1"),
 "chosen_body_21_padded_number": base.replace("chosen m 1 v1", "chosen m 1 000000000000000000007"),
}
for k, t in cases.items():
    a, b = state_case(CXX, "st-c-" + k, t), state_case(RS, "st-r-" + k, t)
    def norm(x): return x.split(":")[0] if x.startswith("exit") else x
    print(f"{'SAME' if norm(a)==norm(b) else 'DIFF'} | state {k}\n   C++: {a}\n   Rust: {b}")
