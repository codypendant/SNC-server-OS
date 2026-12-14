# A client DELETE of a System.SlotState object (found via INDEX 0x80000002).
import sys, os, struct, tempfile, shutil, time
TESTS = __import__("os").path.join(__import__("os").path.dirname(__import__("os").path.abspath(__file__)), "..", "..", "tests")
sys.argv = [sys.argv[0], __import__("os").environ.get("SNC_BUILD", "build")]
sys.path.insert(0, TESTS)
import test_fail_closed as fc
sys.path.insert(0, __import__("os").path.dirname(__import__("os").path.abspath(__file__)))
from snclib import hdr, req, INDEX, DELETE, EXEC, OP_GET_BALANCE, OP_DEPOSIT
work = tempfile.mkdtemp(prefix="scratch-d-ss-", dir="/tmp")
c = fc.Cluster(work, groups=2, async_replica=False, v2=True)
try:
    ids, slot = c.create(1, 10, in_slot=10)
    src = 2 * c.info(1, slot)["map_group"] + 1; dst = 4 - src
    hot = [i for i in ids]  # some in slot
    out, err = c.ctl("move", slot, c.group_of(dst)); print("move", out[:80], err[-200:])
    for k in (src, dst):
        print("node", k, "info", c.info(k, slot))
    for k in (src, dst):
        r = req(c.client[k], hdr(INDEX, 0x80000002, struct.pack("<II", 10, 0) + struct.pack("<H", slot)))
        print("node", k, "INDEX slotstate", r["status"], len(r["body"]) // 16)
        if r["status"] == 0 and r["body"]:
            sid = r["body"][:16]
            d = req(c.client[k], hdr(DELETE, 0, target=sid)); print("  DELETE", d["status"])
            time.sleep(0.3)
            print("  info after", c.info(k, slot))
    # serving check on dst for an object in the slot
    in_slot = [i for i in ids if True]
    sts = fc.statuses(c.client[dst], ids)
    print("dst statuses", {k: v for k, v in list(sts.items())[:3]}, "...")
    print("STATUS dst", c.ask(dst, "STATUS"))
    # restart the destination primary
    c.kill(dst); c.start(dst)
    fc.wait(lambda: c.role(dst) in ("p", "n"), "dst restart", timeout=30)
    time.sleep(1)
    print("after restart info", c.info(dst, slot))
    print("STATUS dst", c.ask(dst, "STATUS"))
    sts = fc.statuses(c.client[dst], ids); print("dst statuses after restart", fc.statuses(c.client[dst], ids))
    print("src statuses", fc.statuses(c.client[src], ids))
finally:
    c.stop()
    for f in os.listdir(work):
        if f.startswith("n") and f.endswith(".log"):
            t = open(f"{work}/{f}").read()
            if "abort" in t.lower() or "fatal" in t.lower(): print(f, t[-800:])
    shutil.rmtree(work, ignore_errors=True)
