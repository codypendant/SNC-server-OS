"""Duet probe (PR 808): --port 65535 --shards 2 on both engines: what each says and what it listens on."""
import os, subprocess, sys, tempfile, time
sys.path.insert(0, "/tmp/duet807/w808/tests")
import witness_state
work = tempfile.mkdtemp(dir="/tmp/duet807/probe_run")
auth = witness_state.Authority("/tmp/duet807/build", work)
try:
    for e in ("/tmp/duet807/build/snc_server", "/tmp/duet807/t808/release/snc_rs_server"):
        log = f"{work}/{os.path.basename(e)}.port.log"
        p = subprocess.Popen([e, "--shards", "2", "--port", "65535", "--host", "127.0.0.4", *auth.args],
                             stdout=open(log, "w"), stderr=subprocess.STDOUT)
        time.sleep(2)
        said = [l for l in open(log) if "shards=" in l]
        mine = [int(l.split()[1].split(":")[1], 16) for l in open("/proc/net/tcp").readlines()[1:]
                if l.split()[1].startswith("0400007F:") and l.split()[3] == "0A"]
        print(os.path.basename(e), said, "listening:", mine, flush=True)
        p.terminate(); p.wait(); time.sleep(0.5)
finally:
    auth.stop()
