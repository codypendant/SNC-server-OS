#!/usr/bin/env python3
"""A client deletes the destination's SlotState object of a moved slot:
does the slot go offline after the destination restarts?

Usage: repro_slot_state.py BUILD_DIR"""
import os, shutil, struct, sys, tempfile
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../tests"))

sys.argv = sys.argv[:2]
import test_fail_closed as fc  # noqa: E402
from repro_session import req  # noqa: E402

DELETE, INDEX, SLOT_INDEX = 3, 6, 0x80000002


def main():
    work = tempfile.mkdtemp(prefix="snc-sysobj-")
    c = fc.Cluster(work, groups=2)
    try:
        ids, S = c.create(1, 1, in_slot=10)
        a = fc.owner_primary(c, S)
        b = 3 if a == 1 else 1
        out, err = c.ctl("move", S, c.group_of(b))
        assert out == "DONE", out + err
        print("moved slot", S, "to node", b, "info", {k: c.info(b, S)[k] for k in ("phase", "serving")},
              "balance", fc.balance(c.client[b], ids[0]))
        st, _, _, body = req(c.client[b], INDEX, SLOT_INDEX, args=struct.pack("<II", 16, 0) + struct.pack("<H", S))
        print("INDEX slot-state lookup:", st, len(body) // 16, "id(s)")
        st, _, _, _ = req(c.client[b], DELETE, 0, body[:16])
        print("client DELETE of slot-state object:", st,
              "info", {k: c.info(b, S)[k] for k in ("phase", "serving")})
        fc.wait(lambda: c.info(c.peer(b), S)["phase"] == 0, "standby applied the delete", 10)
        c.kill(b)
        c.start(b)
        fc.wait(lambda: c.role(b) in ("p", "n"), "B restarted")
        import time
        time.sleep(2)
        i = c.info(b, S)
        print("after restart: info", {k: i[k] for k in ("phase", "serving", "live_count")}, i.get("proof"),
              "balance", fc.balance(c.client[b], ids[0]))
    finally:
        c.stop()
        shutil.rmtree(work)


main()
