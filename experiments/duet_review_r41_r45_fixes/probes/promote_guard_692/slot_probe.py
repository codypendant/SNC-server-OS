import sys, time
sys.argv = [sys.argv[0], "/home/user/b490"]
sys.path.insert(0, "/home/user/w490/tests")
import test_health as th
import test_proven as tp
pr = th.Pair(extra=tp.TIMEOUT0)
try:
    assert tp.wait_proven(pr, "1")
    for ep in (f"127.0.0.1:{pr.adm[1]}", f"0.0.0.0:{pr.adm[1]}"):
        print(ep.split(":")[0], "->", th.ask(pr.wit[0], f"SLOT {pr.uuid} {ep}", 5)[0])
finally:
    pr.stop()
