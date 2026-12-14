"""S5: a client deletes the SOURCE's SEALED slot state in the middle of a
move (placement STAGED), the source primary restarts (SIGKILL), a client
writes to an object of the slot at the source, and the move then finishes.
This is tests/test_fail_closed.py scenario F2 with the seal removed by a
client DELETE instead of by a lossy promotion.

Guarantee at risk: AFR-G-37 and acknowledged-write durability: a write the
source acknowledges after its seal would be missing at the destination,
which activates the copy staged from the sealed source.
Expected: no acknowledged write is lost (the source refuses the write, or the
move does not commit over it). Cases: control (no delete) and attack."""
import os, sys, struct, time, tempfile, shutil
here = os.path.dirname(os.path.abspath(__file__))
build = os.environ.get("SNC_BUILD", "build")
sys.argv = [sys.argv[0], build] + sys.argv[1:]
sys.path.insert(0, os.environ.get("SNC_TESTS", os.path.join(here, "..", "..", "tests")))
import test_fail_closed as fc  # noqa: E402
sys.path.insert(0, here)
from duetlib import *  # noqa: E402

def case(name):
    work = tempfile.mkdtemp(prefix=f"duet-s5{name}-", dir="/tmp")
    c = fc.Cluster(work, groups=2, async_replica=False, v2=True)
    try:
        ids, S = c.create(1, 1, in_slot=30)
        a = fc.owner_primary(c, S)
        b = 3 if a == 1 else 1
        _, bal0 = fc.balance(c.client[a], ids[0])
        out, err = c.ctl("move", "--stop-after", "staged", S, c.group_of(b))
        print(f"[{name}] slot {S}: move from node {a} to node {b}'s group, stopped: {out!r}; source phase {c.info(a, S)['phase']}")
        if name == "attack":
            st, sids = index_ids(c.client[a], 0x80000002, struct.pack("<H", S))
            if not sids:
                sids, _ = system_sweep(c.client[a])
                print(f"[{name}] INDEX refused; neighbour sweep (as PR #286's test) found {len(sids)} system object(s); deleting each")
                for t in sids:
                    d = req(c.client[a], hdr(DELETE, 0, target=t))
                    print(f"[{name}] DELETE {t.hex()}: {sname(d['status'])}")
            else:
                d = req(c.client[a], hdr(DELETE, 0, target=sids[0]))
                print(f"[{name}] source DELETE of its slot state: {sname(d['status'])}")
        c.kill(a); c.start(a)
        fc.wait(lambda: c.role(a) in ("p", "n"), "source restart", timeout=30)
        time.sleep(1)
        ia = c.info(a, S)
        print(f"[{name}] source after SIGKILL + restart: phase {ia['phase']} serving {ia['serving']}")
        w = fc.deposit(c.client[a], ids[0], 777)
        print(f"[{name}] deposit 777 at the source: {fc.STATUS.get(w, w)}")
        out, err = c.ctl("move", S, c.group_of(b))
        print(f"[{name}] finish the move: {out!r}")
        sa, bal_a = fc.balance(c.client[a], ids[0])
        sb, bal_b = fc.balance(c.client[b], ids[0])
        acked = w == 0
        held = [x for x in (bal_a, bal_b) if x is not None]
        lost = acked and (bal0 + 777) not in held
        print(f"[{name}] after the move: source {fc.STATUS.get(sa, sa)} balance {bal_a}; destination {fc.STATUS.get(sb, sb)} balance {bal_b}; "
              f"before the move {bal0}; deposit acknowledged: {acked}")
        verdict(f"S5.{name}.seal", "the source stays sealed across its restart: the write is refused E_MIGRATING and the move finishes DONE",
                f"source phase {ia['phase']} serving {ia['serving']}; deposit {fc.STATUS.get(w, w)}; move {out!r}",
                w == 18 and out == "DONE")
        verdict(f"S5.{name}.loss", "no acknowledged write lost: refused at the source, or held by whichever node serves the object",
                f"deposit {fc.STATUS.get(w, w)}; move {out!r}; serving balance {held}", not lost)
    finally:
        c.stop()
        shutil.rmtree(work, ignore_errors=True)

for n in (sys.argv[2:] or ["control", "attack"]):
    case(n)
