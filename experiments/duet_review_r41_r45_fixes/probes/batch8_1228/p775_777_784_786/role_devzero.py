import os, sys, shutil, subprocess, signal
sys.path.insert(0, "/tmp/duet775b/w784/tests")
import witness_state
from ports import free_ports
B, RS, W = sys.argv[1], sys.argv[2], sys.argv[3]
os.makedirs(W, exist_ok=True)
auth = witness_state.Authority(B, W)
try:
    (port,) = free_ports(1)
    for name, binary in (("cxx", f"{B}/snc_server"), ("rs", RS)):
        d = f"{W}/d_{name}"
        p = subprocess.Popen([binary, "--shards", "1", "--port", str(port), *auth.args, "--data-dir", d], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        for line in p.stdout:
            if line.startswith("snc_rs_server: port") or "listening" in line or line.startswith("space uuid"): break
        import time; time.sleep(2); p.send_signal(signal.SIGTERM); p.wait(20)
        os.unlink(f"{d}/role"); os.symlink("/dev/zero", f"{d}/role")
        cmd = f"ulimit -v 2000000; exec {binary} --shards 1 --port {port} {' '.join(auth.args)} --data-dir {d}"
        try:
            r = subprocess.run(["bash", "-c", cmd], capture_output=True, text=True, timeout=60)
            print(name, "exit", r.returncode, (r.stderr.strip().splitlines() or [""])[-1][:200])
        except subprocess.TimeoutExpired:
            print(name, "still running after 60 s")
finally:
    auth.stop()
