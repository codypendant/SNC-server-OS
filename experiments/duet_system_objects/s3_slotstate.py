"""S3: a client deletes a System.SlotState object after a completed slot
move, then the destination primary restarts (SIGKILL, WAL recovery).
Two groups, each a primary and a sync standby (tests/test_fail_closed.py
Cluster, placement v2). The slot-state ID is found by INDEX 0x80000002 with
the slot number as key (a 2-byte key: every slot is enumerable).

Guarantee at risk: AFR-G-37 (MS-1..MS-4: a node serves a slot exactly when
placement gives it to its group and its local slot state proves the
arrival) and availability of the moved objects.
Cases: control (no delete), attack (delete on both groups' primaries, as
the original 2026-12-14 run did) and attack_dst (destination only).
Objects of the moved slot are identified empirically: those that answer
non-OK at the destination before the move and OK after it."""
import os, sys, struct, time, tempfile, shutil
here = os.path.dirname(os.path.abspath(__file__))
build = os.environ.get("SNC_BUILD", "build")
sys.argv = [sys.argv[0], build] + sys.argv[1:]
sys.path.insert(0, os.environ.get("SNC_TESTS", os.path.join(here, "..", "..", "tests")))
import test_fail_closed as fc  # noqa: E402
sys.path.insert(0, here)
from duetlib import *  # noqa: E402

def st_of(port, ids):
    return [fc.balance(port, i)[0] for i in ids]

def count(sts):
    out = {}
    for s in sts:
        out[sname(s)] = out.get(sname(s), 0) + 1
    return out

def case(name):
    work = tempfile.mkdtemp(prefix=f"duet-s3{name}-", dir="/tmp")
    c = fc.Cluster(work, groups=2, async_replica=False, v2=True)
    try:
        ids, slot = c.create(1, 10, in_slot=10)
        src = 2 * c.info(1, slot)["map_group"] + 1
        dst = 4 - src
        before = st_of(c.client[dst], ids)
        out, err = c.ctl("move", slot, c.group_of(dst))
        print(f"[{name}] slot {slot}: move group of node {src} -> group of node {dst}: {out[:100]!r}")
        after = st_of(c.client[dst], ids)
        moved = [i for i, b, a in zip(ids, before, after) if b != 0 and a == 0]
        print(f"[{name}] objects of slot {slot} now served at node {dst}: {len(moved)} of {len(ids)} created")
        info = c.info(dst, slot)
        print(f"[{name}] node {dst} MOVE INFO before: serving={info['serving']} phase={info['phase']} proof={info.get('proof')}")
        if name.startswith("attack"):
            for k in ((dst,) if name == "attack_dst" else (src, dst)):
                st, sids = index_ids(c.client[k], 0x80000002, struct.pack("<H", slot))
                print(f"[{name}] node {k} INDEX 0x80000002 key=slot: {sname(st)} ids={[i.hex() for i in sids]}")
                if not sids:
                    sids, _ = system_sweep(c.client[k])
                    print(f"[{name}] INDEX refused; neighbour sweep (as PR #286's test) found {len(sids)} system object(s); deleting each")
                    for t in sids:
                        d = req(c.client[k], hdr(DELETE, 0, target=t))
                        print(f"[{name}] DELETE {t.hex()}: {sname(d['status'])}")
                else:
                    d = req(c.client[k], hdr(DELETE, 0, target=sids[0]))
                    print(f"[{name}] node {k} DELETE slot state: {sname(d['status'])}")
            time.sleep(0.3)
            info = c.info(dst, slot)
            print(f"[{name}] node {dst} after delete, before restart: serving={info['serving']} proof={info.get('proof')}; "
                  f"moved objects at dst: {count(st_of(c.client[dst], moved))}; STATUS: {c.ask(dst, 'STATUS')}")
        c.kill(dst); c.start(dst)
        fc.wait(lambda: c.role(dst) in ("p", "n"), "dst restart", timeout=30)
        time.sleep(1)
        info = c.info(dst, slot)
        at_dst = count(st_of(c.client[dst], moved))
        at_src = count(st_of(c.client[src], moved))
        print(f"[{name}] after SIGKILL + restart of node {dst}: serving={info['serving']} proof={info.get('proof')}; STATUS: {c.ask(dst, 'STATUS')}")
        print(f"[{name}] moved objects answer at dst {at_dst}, at src {at_src}")
        ok = at_dst.get("OK", 0) == len(moved) and len(moved) > 0
        verdict(f"S3.{name}", f"all {len(moved)} moved objects served at the destination after its restart",
                f"destination {at_dst}, source {at_src}", ok)
        if name == "attack_dst":
            # Repair attempts named in the corpus (docs/MIGRATION_FAIL_CLOSED.md): not exhaustive.
            out, err = c.ctl("placement", "backfill", timeout=180)
            print(f"[{name}] repair 1, snc_ctl placement backfill: {out[:160]!r} {err[-160:]!r}")
            print(f"[{name}]   then dst {count(st_of(c.client[dst], moved))}, serving={c.info(dst, slot)['serving']}")
            out, err = c.ctl("move", slot, c.group_of(src), timeout=120)
            print(f"[{name}] repair 2, move the slot back to node {src}'s group: {out[:160]!r} {err[-200:]!r}")
            print(f"[{name}]   then dst {count(st_of(c.client[dst], moved))}, src {count(st_of(c.client[src], moved))}")
    finally:
        c.stop()
        shutil.rmtree(work, ignore_errors=True)

for n in (sys.argv[2:] or ["control", "attack", "attack_dst"]):
    case(n)
