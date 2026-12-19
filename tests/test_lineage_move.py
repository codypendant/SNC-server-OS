#!/usr/bin/env python3
"""N4 through snc_server and snc_ctl (docs/AFR_SPACE_LINEAGE.md 4): a slot moves
only between groups on one lease lineage. The harness of tests/test_fail_closed.py
(three witnesses, two groups of a primary and a standby).

  verbs    a move held at PREPARED: MOVE SEAL and MOVE STAGE naming another
           authority are refused E_LINEAGE, and without the field as bad
           requests; nothing sealed or staged; the move then completes.
  refused  group 1's primary replaced by a node reporting another authority:
           the driver refuses before PREPARED (no move recorded).
  abort    that node reports the same authority but refuses the stage
           E_LINEAGE: the driver aborts the move instead of retrying, and
           the source is left serving.
  zero     both groups' primaries report no authority: refused.
  export_other
           group 0's primary replaced by a node whose ROLE reports the
           cluster's authority and whose export reports another: aborted
           before the seal, nothing staged.
  resume_seal, resume_stage, resume_final
           a move held at PREPARED (an empty slot; a slot with objects) or
           SEALED, then group 1's primary replaced by a node on another
           authority: the driver carrying on the move (no comparison, the
           move is recorded) sends each side the other's authority, and
           aborts on the refusal (the source's seal; the stand-in's copy
           ahead or final stage).

snc_ctl exits 1 for REFUSED and for a lineage abort.

The stand-in for group 1's primary answers plaintext on its admin port, so
this test is not in the TLS suite (the verbs are parsed the same way there).
"""
import os
import shutil
import subprocess
import socket
import sys
import tempfile
import threading

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_fail_closed as fc  # noqa: E402


def move_of(c):
    """(id, epoch, state) of the move in the placement, or None."""
    p = c.placement()
    if " move=" not in p:
        return None
    f = p.split(" move=", 1)[1].split()[0].split(":")
    return f[0], int(f[4]), f[5]


def slot_with_objects(c):
    ids, S = c.create(1, 1, in_slot=8)
    assert fc.owner_primary(c, S) == 1, S
    return S


def ctl(c, *args):
    """snc_ctl's (stdout, exit code)."""
    r = subprocess.run([f"{c.bin}/snc_ctl", "--control", c.control] + [str(a) for a in args],
                       capture_output=True, text=True, timeout=60)
    return r.stdout.strip() + r.stderr[-300:] * (r.returncode not in (0, 1)), r.returncode


def other_authority(c):
    return "%x" % (int(c.lease_authority, 16) ^ 0x5a5a)


def empty_slot(c):
    S = next(s for s in range(8, 2048) if fc.owner_primary(c, s) == 1 and c.info(1, s)["live_count"] == 0)
    return S


class FakeNode:
    """Answers a primary's admin port: ROLE as a primary on `authority`,
    STAGE as `stage`, HAVE with nothing; keeps every line asked."""

    def __init__(self, port, authority, stage="NO E_LINEAGE"):
        self.authority, self.stage, self.asked, self.lines = authority, stage, [], []
        self.export = None
        self.s = socket.socket()
        self.s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.s.bind(("127.0.0.1", port))
        self.s.listen(16)
        self.t = threading.Thread(target=self.serve, daemon=True)
        self.t.start()

    def answer(self, line):
        self.asked.append(line.split(" ", 3)[:3])
        self.lines.append(line)
        if line.startswith("MOVE ROLE"):
            return f"ROLE p 1 {self.authority}"
        if line.startswith("MOVE HAVE"):
            return "HAVE 0"
        if line.startswith("MOVE STAGE"):
            return self.stage
        if line.startswith("MOVE EXPORT") and self.export:
            return self.export
        if line.startswith("MOVE UNSEAL"):
            return "OK"
        return "NO unknown request"

    def serve(self):
        while True:
            try:
                conn, _ = self.s.accept()
            except OSError:
                return
            with conn:
                buf = b""
                while b"\n" not in buf:
                    d = conn.recv(1 << 20)
                    if not d:
                        break
                    buf += d
                if b"\n" in buf:
                    conn.sendall((self.answer(buf.split(b"\n")[0].decode()) + "\n").encode())

    def close(self):
        self.s.close()


def scenario_verbs(c, ev):
    S = slot_with_objects(c)
    auth = c.lease_authority
    other = "%x" % (int(auth, 16) ^ 0x5a5a)
    out, err = c.ctl("move", "--stop-after", "prepared", S, 1)
    assert out == "STOPPED prepared", out + err
    mid, epoch, state = move_of(c)
    assert state == "prepared", state
    seal = f"MOVE SEAL {S} {mid} 1 {epoch}"
    stage = f"MOVE STAGE {S} {mid} 0 {epoch}"
    have = c.ask(1, f"MOVE HAVE {S}")
    objs = have.split(" ", 1)[1]
    assert int(objs.split()[0]) >= 1, have
    r = {
        "seal_other": c.ask(1, f"{seal} authority={other}"),
        "seal_omitted": c.ask(1, seal),
        "seal_untagged": c.ask(1, f"{seal} {auth}"),
        "stage_other": c.ask(3, f"{stage} authority={other} 0 0 0 0"),
        "stage_omitted": c.ask(3, f"{stage} 0 0 0 0"),
        # An old driver's copy ahead (FINAL COUNT DIGEST where AUTHORITY now goes), with objects.
        "stage_old": c.ask(3, f"{stage} 0 0 0 {objs}"),
        "stage_untagged": c.ask(3, f"{stage} {auth} 0 0 0 {objs}"),
        # A count no line can hold, or not a whole number: refused before anything is allocated for it.
        "stage_count": c.ask(3, f"{stage} authority={auth} 0 0 0 100000100000000 {objs.split()[1]}"),
        "stage_count_token": c.ask(3, f"{stage} authority={auth} 0 0 0 1x {objs.split()[1]}"),
    }
    ev.update(slot=S, **{k: v[:24] for k, v in r.items()})
    assert r["seal_other"].startswith("NO E_LINEAGE"), r
    assert r["stage_other"].startswith("NO E_LINEAGE"), r
    for k in ("seal_omitted", "seal_untagged", "stage_omitted", "stage_old", "stage_untagged", "stage_count",
              "stage_count_token"):
        assert r[k] == "NO bad request", (k, r[k])
    assert c.info(1, S)["phase"] != 2 and c.info(1, S)["serving"] == 1
    assert c.ask(3, f"MOVE HAVE {S}") == "HAVE 0"
    assert int(c.ask(1, "MOVE ROLE").split()[3], 16) == int(auth, 16)
    assert int(c.info(3, S)["authority"], 16) == int(auth, 16)
    out, err = c.ctl("move", S, 1)
    assert out == "DONE", out + err
    fc.wait(lambda: c.info(3, S)["serving"] == 1, "the slot served by group 1")


def stand_in(c, authority, stage="NO E_LINEAGE", group=1):
    """The group's nodes stopped; a stand-in answers on its primary's admin port."""
    for k in (2 * group + 1, 2 * group + 2):
        c.kill(k)
    return FakeNode(c.admin[2 * group + 1], authority, stage)


def stage_peer(line):
    """The authority a MOVE STAGE line carries (after slot, move, from, epoch)."""
    f = line.split()[6]
    assert f.startswith("authority="), line
    return int(f.split("=", 1)[1], 16)


def scenario_refused(c, ev):
    S = slot_with_objects(c)
    other = "%x" % (int(c.lease_authority, 16) ^ 0x5a5a)
    fake = stand_in(c, other)
    try:
        out, rc = ctl(c, "move", S, 1)
    finally:
        fake.close()
    ev.update(slot=S, driver=out[:80])
    assert out.startswith("REFUSED lineage") and rc == 1, (out, rc)
    assert move_of(c) is None, c.placement()
    assert all(a[1] == "ROLE" for a in fake.asked), fake.asked  # nothing else was asked of it
    i = c.info(1, S)
    assert i["serving"] == 1 and i["phase"] != 2, i


def scenario_abort(c, ev):
    S = slot_with_objects(c)
    fake = stand_in(c, c.lease_authority)
    try:
        out, rc = ctl(c, "move", S, 1)
    finally:
        fake.close()
    stages = sum(1 for a in fake.asked if a[1] == "STAGE")
    ev.update(slot=S, driver=out[:80], stages_sent=stages)
    assert out.startswith("ABORTED destination STAGE: NO E_LINEAGE") and rc == 1, (out, rc)
    assert stages == 1, fake.asked  # aborted, not retried
    assert move_of(c) is None, c.placement()
    i = c.info(1, S)
    assert i["serving"] == 1 and i["phase"] != 2, i


def scenario_zero(c, ev):
    S = slot_with_objects(c)
    fakes = [stand_in(c, "0", group=g) for g in (0, 1)]
    try:
        out, rc = ctl(c, "move", S, 1)
    finally:
        for f in fakes:
            f.close()
    ev.update(driver=out[:80])
    assert out.startswith("REFUSED lineage") and rc == 1, (out, rc)
    assert move_of(c) is None, c.placement()


def held_then_replaced(c, S, step):
    out, rc = ctl(c, "move", "--stop-after", step, S, 1)
    assert out == f"STOPPED {step}", out
    fake = stand_in(c, other_authority(c))
    try:
        out, rc = ctl(c, "move", S, 1)
    finally:
        fake.close()
    assert move_of(c) is None, c.placement()
    fc.wait(lambda: c.info(1, S)["serving"] == 1 and c.info(1, S)["phase"] != 2, "the source serving again")
    return out, rc, fake


def scenario_resume_seal(c, ev):
    S = empty_slot(c)
    out, rc, fake = held_then_replaced(c, S, "prepared")
    ev.update(slot=S, driver=out[:80])
    # The source refused the seal naming the stand-in's authority; nothing was staged.
    assert out.startswith("ABORTED source SEAL: NO E_LINEAGE") and rc == 1, (out, rc)
    assert not any(a[1] == "STAGE" for a in fake.asked), fake.asked


def scenario_resume_stage(c, ev):
    S = slot_with_objects(c)
    out, rc, fake = held_then_replaced(c, S, "prepared")
    stages = [l for l in fake.lines if l.startswith("MOVE STAGE")]
    ev.update(slot=S, driver=out[:80], stages_sent=len(stages))
    assert out.startswith("ABORTED destination STAGE: NO E_LINEAGE") and rc == 1, (out, rc)
    assert len(stages) == 1 and stage_peer(stages[0]) == int(c.lease_authority, 16), stages


def scenario_resume_final(c, ev):
    S = slot_with_objects(c)
    out, rc, fake = held_then_replaced(c, S, "sealed")
    stages = [l for l in fake.lines if l.startswith("MOVE STAGE")]
    ev.update(slot=S, driver=out[:80], stages_sent=len(stages))
    assert out.startswith("ABORTED destination STAGE final: NO E_LINEAGE") and rc == 1, (out, rc)
    assert len(stages) == 1 and stages[0].split()[7] == "1", stages
    assert stage_peer(stages[0]) == int(c.lease_authority, 16), stages


def scenario_export_other(c, ev):
    """The source's admin port answered by a node whose export reports another authority than its
    ROLE did: nothing is forwarded under the authority ROLE gave."""
    S = slot_with_objects(c)
    fake = stand_in(c, c.lease_authority, group=0)
    fake.export = f"OBJS 0 0 authority={other_authority(c)} 0"
    try:
        out, rc = ctl(c, "move", S, 1)
    finally:
        fake.close()
    ev.update(slot=S, driver=out[:80])
    assert out.startswith("ABORTED source EXPORT: NO E_LINEAGE") and rc == 1, (out, rc)
    assert not any(a[1] == "SEAL" for a in fake.asked), fake.asked
    assert c.ask(3, f"MOVE HAVE {S}") == "HAVE 0"
    assert move_of(c) is None, c.placement()


def main():
    names = sys.argv[2:] or ["verbs", "refused", "abort", "zero", "resume_seal", "resume_stage", "resume_final", "export_other"]
    for name in names:
        work = tempfile.mkdtemp(prefix=f"snc-lineage-{name}-")
        c = None
        try:
            c = fc.Cluster(work)
            ev = {}
            globals()[f"scenario_{name}"](c, ev)
            print(f"{name}: ok {ev}")
        except Exception:
            print(f"{name}: FAILED; logs in {work}")
            if c:
                for k in sorted(c.server):
                    print(f"--- node {k}")
                    os.system(f"tail -20 {work}/n{k}.log")
            raise
        finally:
            if c:
                c.stop()
            if not os.environ.get("SNC_KEEP"):
                shutil.rmtree(work, ignore_errors=True)
    print("test_lineage_move: ok", " ".join(names))


if __name__ == "__main__":
    main()
