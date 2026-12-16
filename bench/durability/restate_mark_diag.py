#!/usr/bin/env python3
"""Diagnostic, not a judge: runs before restate.py check on a positive mark, on a disposable copy of the replayed
store, so the check's own image is untouched. With the service down it waits for partition readiness (metrics: one
active leader per partition, no unknown or nonzero applied-LSN lag; "ready": false means full replay was not
confirmed before the timeout, not that replay was incomplete), reads every balance twice, and lists the
invocations still pending. Accounts below what a probe read saw before the mark are printed with their pre-mark
history (pre-service evidence). Then the service runs, pending invocations are delivered, and those accounts are read
again (post-delivery evidence, printed separately). Always exits 0.
  restate_mark_diag.py RESTATE_DIR ACKS START
"""
import json
import os
import re
import shutil
import subprocess
import sys
import time
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import restate  # noqa: E402
import snc  # noqa: E402


def ready(parts, timeout=120):
    t0 = time.time()
    while True:
        try:
            m = urllib.request.urlopen(f"http://127.0.0.1:{restate.NODE}/metrics", timeout=5).read().decode()
            leaders = int(re.search(r"^restate_num_active_partition_leaders\{[^}]*\} (\d+)", m, re.M).group(1))
            unknown = int(re.search(r"^restate_partition_num_unknown_applied_lsn_lag\{[^}]*\} (\d+)", m, re.M).group(1))
            lag = max(float(x) for x in re.findall(r"^restate_partition_applied_lsn_lag\{[^}]*\} (\S+)", m, re.M))
            ok = leaders == parts and unknown == 0 and lag == 0
            if ok or time.time() > t0 + timeout:
                return {"ready": ok, "leaders": leaders, "unknown_lag": unknown, "max_lag": lag,
                        "s": round(time.time() - t0, 1)}
        except (OSError, AttributeError, ValueError):
            if time.time() > t0 + timeout:
                return {"ready": False, "metrics": "unavailable", "s": round(time.time() - t0, 1)}
        time.sleep(0.5)


def main():
    rdir, acks, start = sys.argv[1], sys.argv[2], int(sys.argv[3])
    t0, t1 = int(os.environ["DLW_MARK_NS"]), int(os.environ["DLW_MARK_END_NS"])
    if os.environ.get("DLW_IMAGE_END_NS", str(t1)) != str(t1):
        return
    acc, _, _ = snc.bounds(acks, t0, t1, start, t1)
    ids = sorted(acc)
    work = os.environ["DLW_MNT"].rstrip("/") + "-diag"
    shutil.rmtree(work, ignore_errors=True)
    os.makedirs(f"{work}/mnt")
    subprocess.run(["cp", "-a", os.path.join(os.environ["DLW_MNT"], "restate"), f"{work}/mnt/"], check=True)
    os.environ["DLW_MNT"] = f"{work}/mnt"
    os.environ["RESTATE_DEFAULT_RETRY_POLICY__MAX_INTERVAL"] = "1s"
    parts = int(os.environ.get("RESTATE_DEFAULT_NUM_PARTITIONS", 24))
    try:
        procs = restate.server(rdir, service=False)
        try:
            rd = ready(parts)
            r1 = restate.pick(restate.balances(), ids)
            time.sleep(5)
            r2 = restate.pick(restate.balances(), ids)
            pend = restate.query("SELECT target_service_key AS k, target_handler_name AS h, status FROM sys_invocation "
                                 "WHERE status <> 'completed'")
        finally:
            restate.stop(procs)
        bad = sorted({x for x, *_ in snc.seen_bad(acc, r1)})
        print("MARKDIAG pre-service " + json.dumps({"mark_ns": t0, "ready": rd, "pending": len(pend),
                                                     "changed_in_5s": sum(r1[x] != r2[x] for x in ids),
                                                     "seen_bad": len(bad)}), flush=True)
        if not bad:
            return
        hist = {x: [] for x in bad}
        for ln in open(acks):
            k, a, b, sent, acked = ln.split()
            for x in bad:
                if a == x and k == "o" or b == x and k in "adn":
                    hist[x].append([k, a[-4:], round((int(sent) - t0) / 1e6, 1),
                                    round((int(acked) - t0) / 1e6, 1) if int(acked) else None,
                                    int(b, 16) if k == "o" else None])
        for x in bad:
            print("MARKDIAG pre-service account " + json.dumps({
                "acct": x, "read": r1[x], "read_5s_later": r2[x], "seen": acc[x][4], "acked_base": acc[x][1],
                "pending": [p for p in pend if p.get("k") == restate.key(x)],
                "ms_from_mark": [h for h in hist[x] if h[3] is None or -5000 < h[3] < 1000]}), flush=True)
        procs = restate.server(rdir)
        try:
            restate.wait_serving()
            left, _ = restate.delivered()
            r3 = restate.pick(restate.balances(), bad)
        finally:
            restate.stop(procs)
        print("MARKDIAG post-delivery " + json.dumps({"pending_left": left, "accounts": {x: r3[x] for x in bad}}),
              flush=True)
    except (OSError, RuntimeError, SystemExit, subprocess.CalledProcessError) as e:
        print(f"MARKDIAG failed: {e!r}", flush=True)
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
