import sys, struct, time
sys.argv = [sys.argv[0], "/home/user/b490"]
sys.path.insert(0, "/home/user/w490/tests")
import test_primary_lease as tpl
th, fc = tpl.th, tpl.fc
pr = th.Pair(proxied=True, extra=("--shards", "1"))
try:
    ids = [fc.create_here(pr.to0_cli) for _ in range(4)]
    assert pr.nodes[0].wait_for(r"standby back in sync", 30), pr.nodes[0].text()
    for x in pr.proxies: x.cut()
    assert pr.wait_promoted(th.FAILOVER_MS / 1000 + 10), "not promoted"
    new = fc.oid_bytes(fc.create_here(pr.cli[1]))
    st_read = tpl.read(pr.cli[0], ids[0])[0]
    idx = fc.request_once(pr.cli[0], 6, 1, b"\0" * 16, struct.pack("<II", 16, 0) + b"e", 2)[0]
    dele = fc.request_once(pr.cli[0], 3, 0, new, b"", 2)[0]
    print("ONE SHARD: read", st_read, "index", idx, "delete", dele, "E_STALE =", fc.E_STALE)
finally:
    pr.stop()
