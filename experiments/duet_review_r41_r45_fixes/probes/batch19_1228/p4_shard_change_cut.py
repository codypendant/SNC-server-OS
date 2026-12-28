"""Duet probe p4: a shard-count change (2->1, 2->4, 4->2 ...) killed at EVERY file-namespace step (unlink/rename/rmdir
under the data dir), after and before the step. For each state: rule E (from the files), streams not in the manifest
(rule L's leftovers), C++ starts with 1/2/4 shards and acknowledged accounts lost, and the C++ start with 1/2/4 after
the unlisted streams are removed by hand (what rule L would do if its check passes)."""
import glob, os, shutil, signal, sys, tempfile, time, struct
EXP, BUILD, TESTS = sys.argv[1], sys.argv[2], sys.argv[3]
sys.argv = [sys.argv[0], BUILD]
sys.path.insert(0, EXP); sys.path.insert(0, TESTS)
import missing_log as ml
import witness_state, test_fail_closed as fc
OPX = "/tmp/duet827/bin/opexit.so"

def manifest_streams(d):
    slots = []
    for n in "ab":
        sb = open(f"{d}/superblock.{n}", "rb").read()
        slots += [struct.unpack_from("<Q24xQ", sb, at + 16) for at in (0, 4202496) if sb[at:at + 8] == b"SNCSUPR1"]
    ck = max(slots)[1]
    m = open(f"{d}/ckpt/{ck:016x}/manifest", "rb").read()
    at = 8 + 2 + 8 + 16 + 2 + 4 + 2 + 2 * 4096
    return struct.unpack_from("<I", m, at)[0]

def streams(d):
    return sorted(int(os.path.basename(p)[1:]) for p in glob.glob(f"{d}/wal/s*"))

def main():
    work = tempfile.mkdtemp(prefix="p4-", dir="/tmp/duet827")
    auth = witness_state.Authority(BUILD, work)
    try:
        for frm, to in [(2, 1), (2, 4), (4, 2), (4, 1)]:
            base = f"{work}/base{frm}"
            s = ml.Server(base, auth.args, frm, ckpt="0")
            ids = [fc.create_here(s.base + k) for k in range(frm) for _ in range(15)]
            s.end(signal.SIGTERM)
            s = ml.Server(base, auth.args, frm, ckpt="1"); time.sleep(2.5); s.end(signal.SIGTERM)
            s = ml.Server(base, auth.args, frm, ckpt="0")
            ids += [fc.create_here(s.base + k) for k in range(frm) for _ in range(15)]
            s.end(signal.SIGTERM)
            # list the steps of an uncut start
            probe = f"{work}/probe"; shutil.copytree(base, probe); log = f"{work}/ops.log"
            if os.path.exists(log): os.unlink(log)
            s = ml.Server(probe, auth.args, to, {"LD_PRELOAD": OPX, "DUET_DIR": probe, "DUET_LOG": log}, ckpt="0"); s.end(signal.SIGTERM)
            ops = [l.split()[1] + " " + l.split()[2].replace(probe, "") for l in open(log)] if os.path.exists(log) else []
            shutil.rmtree(probe)
            # only steps before READY matter (the start); count them by the start alone
            print(f"== {frm} -> {to} shards, {len(ids)} accounts; steps of the start:", len(ops))
            for i, o in enumerate(ops, 1): print(f"   {i:2} {o}")
            for n in range(1, len(ops) + 1):
                for before in (False, True):
                    d = f"{work}/cut"; shutil.copytree(base, d)
                    env = {"LD_PRELOAD": OPX, "DUET_DIR": d, "DUET_N": str(n)} | ({"DUET_BEFORE": "1"} if before else {})
                    c = ml.Server(d, auth.args, to, env, ckpt="0")
                    if c.up: c.end(signal.SIGKILL)
                    else: c.p.wait()
                    r = ml.rule(d); listed = manifest_streams(d); present = streams(d)
                    unlisted = [x for x in present if x >= listed]
                    res = []
                    for k in (1, 2, 4) if frm != to else ():
                        e = f"{work}/e"; shutil.copytree(d, e)
                        sv = ml.Server(e, auth.args, k, ckpt="0")
                        res.append(f"{k}:" + (f"ok/{len(ids) - ml.alive(sv, ids)}lost" if sv.up else "REFUSE"))
                        sv.end(); shutil.rmtree(e)
                    resL = []
                    if unlisted:
                        for k in (1, 2, 4):
                            e = f"{work}/e"; shutil.copytree(d, e)
                            for x in unlisted: shutil.rmtree(f"{e}/wal/s{x:03}")
                            sv = ml.Server(e, auth.args, k, ckpt="0")
                            resL.append(f"{k}:" + (f"ok/{len(ids) - ml.alive(sv, ids)}lost" if sv.up else "REFUSE"))
                            sv.end(); shutil.rmtree(e)
                    print(f"  kill {'before' if before else 'after '} step {n:2} ({ops[n-1]}): exit={c.p.returncode} manifest lists {listed} "
                          f"present {present} ruleE={'refuses ' + ','.join(r) if r else 'starts'} | C++ {' '.join(res)} | "
                          f"unlisted removed -> {' '.join(resL) if resL else '-'}")
                    shutil.rmtree(d)
    finally:
        auth.stop(); shutil.rmtree(work)
main()
