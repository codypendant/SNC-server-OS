import os, socket, subprocess, sys, time
cxx, rs, work = sys.argv[1:4]; os.makedirs(work, exist_ok=True)
def free_port():
    s = socket.socket(); s.bind(("127.0.0.1", 0)); p = s.getsockname()[1]; s.close(); return p
def ask(port, line):
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=5) as s:
            s.sendall(line.encode()+b"\n"); return s.recv(4096).decode().strip()
    except OSError: return "<err>"
for tag, b in (("c", cxx), ("r", rs)):
    path = f"{work}/cm.{tag}"; port = free_port()
    p = subprocess.Popen([b, "--port", str(port), "--state", path, "--new-state", "1"], stdout=subprocess.DEVNULL)
    while ask(port, "READ x") == "<err>": time.sleep(0.02)
    print(tag, [ask(port, l) for l in ("COMMIT q 18446744073709551615 z", "PREPARE q 5 9 4 w", "READ q")])
    p.kill(); p.wait(); print(open(path).read())
