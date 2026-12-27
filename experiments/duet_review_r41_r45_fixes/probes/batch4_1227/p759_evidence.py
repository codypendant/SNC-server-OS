# Forces "nothing promoted" in test_health_baseline (standby SIGSTOPped, then the primary killed) to exercise the new evidence path.
import signal, sys, time
sys.path.insert(0, "/tmp/duet757/w759/tests")
sys.argv = ["x", "/tmp/duet757/w759/build"]
import test_health_baseline as hb

def fault(c):
    c.servers[2].send_signal(signal.SIGSTOP)
    t = time.monotonic_ns()
    c.servers[1].send_signal(signal.SIGKILL)
    c.servers[1].wait()
    return t

try:
    hb.run_failover("/tmp/duet757/w759/build", "probe", fault)
    print("PROBE: no failure?")
except AssertionError as e:
    print("PROBE: AssertionError kept:", str(e)[:200])
