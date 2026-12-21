import sys, time, signal
build = sys.argv[1]
sys.argv = ["test_sync_readiness.py", build, "s10_majority_loss", "--json", "/home/user/probe525/js"]
sys.path.insert(0, "/home/user/w490/tests")
import test_sync_readiness as sr
th = sr.th
orig = th.Pair.wait_ready
def wr(self, timeout, term=None):
    st = orig(self, timeout, term=term)
    if term == 0:
        self.nodes[1].signal(signal.SIGSTOP); time.sleep(3.0); self.nodes[1].signal(signal.SIGCONT)
    return st
th.Pair.wait_ready = wr
sr.main()
