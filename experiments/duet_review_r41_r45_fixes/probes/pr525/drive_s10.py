import sys, time
build = sys.argv[1]
sys.argv = ["test_sync_readiness.py", build, "s10_majority_loss", "--json", "/home/user/probe525/j"]
sys.path.insert(0, "/home/user/w490/tests")
import test_sync_readiness as sr
th = sr.th
orig = th.Pair.wait_ready
def wr(self, timeout, term=None):
    st = orig(self, timeout, term=term)
    if term == 0:
        time.sleep(2.0)   # no stall: the standby keeps running
    return st
th.Pair.wait_ready = wr
sr.main()
