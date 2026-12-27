# Duet probe for PR 780: request lines with numbers of more than 20 digits, sent to the C++ and Rust witnesses.
import socket, subprocess, sys, time, os, random
cxx, rs, work = sys.argv[1], sys.argv[2], sys.argv[3]
def ask(port, line):
    s = socket.create_connection(("127.0.0.1", port), timeout=5)
    s.sendall(line.encode() + b"\n")
    out = b""
    while not out.endswith(b"\n"):
        d = s.recv(4096)
        if not d: break
        out += d
    s.close(); return out.decode(errors="replace").strip()
procs = []
ports = {}
for name, b in (("c", cxx), ("r", rs)):
    port = random.randint(20000, 60000)
    st = os.path.join(work, name + ".state")
    p = subprocess.Popen([b, "--port", str(port), "--host", "127.0.0.1", "--id", "0", "--peers", f"127.0.0.1:{port}", "--state", st, "--new-state", "1", "--debug", "1"], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    procs.append(p); ports[name] = port
for name in ports:
    for _ in range(200):
        try: ask(ports[name], "READ up"); break
        except OSError: time.sleep(0.05)
    else: print(name, "did not start", procs[0 if name=="c" else 1].poll())
U = "0123456789abcdef0123456789abcdef"
z21 = "0" * 20 + "1"; z25 = "0" * 24 + "1"
lines = [f"READY {U} 1", f"READY {U} {z21}", f"READY {U} {z25}", f"READY {U} 18446744073709551615",
         f"READY {U} 18446744073709551616", f"DEGRADE {U} 1 {z21}", f"READY {U} 1 after={z21}",
         f"PLACEMENT INIT a b", f"PLACEMENT CAS {z21} c", f"PLACEMENT CAS 1 c", f"PLACEMENT CAS {'0'*20}2 d",
         f"LEASE TAKE {z21}", f"DEBUG SET-COUNTER {z21}", f"DEBUG CLOCK-OFFSET-MS {z21}"]
diff = 0
for l in lines:
    c, r = ask(ports["c"], l), ask(ports["r"], l)
    mark = "SAME" if c == r else "DIFF"; diff += c != r
    print(f"{mark} {l!r}\n   C++:  {c!r}\n   Rust: {r!r}")
for p in procs: p.kill(); p.wait()
print("differences:", diff)
