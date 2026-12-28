"""Duet 784: an op whose result is larger than its max_result (deposit mutated to max_result 0) on both engines.
usage: result_limit.py BUILD CXX_MUT RS_MUT CXX_OK RS_OK WORK"""
import os, sys, subprocess, time, signal, shutil
sys.path.insert(0, "/tmp/duet775b/w784/tests")
B, CM, RM, CO, RO, W = sys.argv[1:7]
sys.argv = [sys.argv[0], B]
import witness_state, test_fail_closed as fc
from ports import free_ports
os.makedirs(W, exist_ok=True)
auth = witness_state.Authority(B, W)
def start(binary, d, port):
    err = open(f"{d}.err", "a")
    p = subprocess.Popen([binary, "--shards", "1", "--port", str(port), *auth.args, "--data-dir", d], stdout=subprocess.DEVNULL, stderr=err)
    import socket
    end = time.time() + 30
    while time.time() < end and p.poll() is None:
        try:
            socket.create_connection(("127.0.0.1", port), 1).close(); break
        except OSError:
            time.sleep(0.2)
    return p
try:
    for eng, mut, ok in (("cxx", CM, CO), ("rs", RM, RO)):
        (port,) = free_ports(1)
        d = f"{W}/d_{eng}"; shutil.rmtree(d, ignore_errors=True)
        p = start(mut, d, port)
        oid = fc.create_here(port)
        b0 = fc.balance(port, oid)
        try:
            st = fc.deposit(port, oid, 5, timeout=3)
        except Exception as e:
            st = f"no answer ({type(e).__name__})"
        try:
            code = p.wait(10)
        except subprocess.TimeoutExpired:
            code = "still running"; p.kill(); p.wait()
        tail = open(f"{d}.err").read().strip().splitlines()[-2:]
        p2 = start(ok, d, port)
        b1 = fc.balance(port, oid)
        p2.send_signal(signal.SIGTERM); p2.wait(20)
        print(f"{eng}: before {b0}; deposit answer {st}; server exit {code}; stderr {tail}; balance after restart with the real binary {b1}", flush=True)
finally:
    auth.stop()
