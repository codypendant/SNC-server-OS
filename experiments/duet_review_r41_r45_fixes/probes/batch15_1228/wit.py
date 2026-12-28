"""Duet probe helpers: start a lone witness (C++ or Rust) and talk to it."""
import os, socket, subprocess, time
CXX = "/tmp/duet807/build/snc_witness"
RS = os.environ.get("RS_WITNESS", "/tmp/duet807/t807/release/snc_rs_witness")

def free_port():
    s = socket.socket(); s.bind(("127.0.0.1", 0)); p = s.getsockname()[1]; s.close(); return p

def ask(port, line, timeout=3):
    try:
        with socket.create_connection(("127.0.0.1", port), timeout) as c:
            c.settimeout(timeout)
            c.sendall(line.encode() + b"\n")
            buf = b""
            while not buf.endswith(b"\n"):
                r = c.recv(4096)
                if not r: break
                buf += r
            return buf.decode(errors="replace").rstrip("\n")
    except OSError as e:
        return f"<{type(e).__name__}>"

def start(binary, state, new=True, env=None, extra=()):
    port = free_port()
    args = [binary, "--port", str(port), "--host", "127.0.0.1", "--id", "0", "--peers", f"127.0.0.1:{port}",
            "--state", state, "--debug", "1", *extra]
    if new: args += ["--new-state", "1"]
    p = subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, env=env)
    end = time.time() + 10
    while time.time() < end:
        if p.poll() is not None: break
        if ask(port, "READ up", 1).startswith("STATE"): break
        time.sleep(0.02)
    return p, port

def finish(p, timeout=10):
    try:
        _, err = p.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        p.kill(); _, err = p.communicate(); return ("HUNG", err.decode())
    return (p.returncode, err.decode())
