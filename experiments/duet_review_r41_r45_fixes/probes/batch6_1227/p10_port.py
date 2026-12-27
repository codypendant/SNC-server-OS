"""P10: --port near 65535 with 2 shards, both engines (in memory, so nothing is written)."""
import sys, subprocess, time, shutil, os
sys.path.insert(0, "/tmp/duet770/out/probes")
from wire import *
RS = sys.argv[1]
root = "/tmp/duet770/scr/p10"; shutil.rmtree(root, ignore_errors=True); os.makedirs(root)
w = Witness(f"{root}/w")
for port in ("65535", "70000"):
    for name, binary in (("cxx", f"{B}/snc_server"), ("rs", RS)):
        p = subprocess.Popen([binary, "--shards", "2", "--port", port, *w.args], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        time.sleep(1.5)
        alive = p.poll() is None
        if alive: p.kill()
        out = p.communicate()[0]
        ports = [l for l in out.splitlines() if "ports" in l or "bind" in l or "listen" in l.lower()]
        print(f"--port {port} {name}: {'running' if alive else 'exit %s' % p.returncode} {ports}")
w.stop()
