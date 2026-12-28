#!/usr/bin/env python3
"""Duet #799 at 8a396db3: do slow state saves stop C++ witness decisions, and do they resume?
Three snc_witness (build of 3f784625; tools/ same as 8a396db3) over test_witness.py's fake pair. Each slow witness's
state dir is matched by the LD_PRELOAD shim slowsync.so; the delay per fsync is read from a flag file at each call.
Per cell: learn, NOT READY + READY (fast), stop the 'down' witnesses, turn the delay on, 5 NOTREADY, 1 DEGRADE, cut the
primary off, wait 8 s for a PROMOTE, turn the delay off, time until the PROMOTE; then the live witnesses' states."""
import os, sys, time, subprocess, shutil, tempfile
sys.path.insert(0, "/tmp/duet794b/w799/tests")
import test_witness as tw
BUILD = sys.argv[1]
SHIM = "/tmp/duet794b/shim/slowsync.so"
def cell(delay, slow, down, base):
    work = tempfile.mkdtemp(prefix="sw-", dir=base)
    flag = f"{work}/flag"; open(flag, "w").write("0")
    prim, sb = tw.FakeNode("p"), tw.FakeNode("s")
    ports = tw.free_ports(3); peers = ",".join(f"127.0.0.1:{p}" for p in ports)
    ws = []
    for i, p in enumerate(ports):
        os.mkdir(f"{work}/w{i}")
        env = dict(os.environ, LD_PRELOAD=SHIM, SLOW_FLAG=flag)
        if i in slow: env["SLOW_DIR"] = f"{work}/w{i}"
        ws.append(subprocess.Popen([f"{BUILD}/snc_witness", "--port", str(p), "--primary", f"127.0.0.1:{prim.port}",
            "--standby", f"127.0.0.1:{sb.port}", "--state", f"{work}/w{i}/state", "--failover-ms", "1000",
            "--poll-ms", "50", "--id", str(i), "--peers", peers, "--new-state", "1"], env=env,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
    try:
        t = time.time() + 10
        while time.time() < t:
            st = [tw.state_of(f"{work}/w{i}/state") if os.path.exists(f"{work}/w{i}/state") else None for i in range(3)]
            if all(s and s[1] == tw.UUID for s in st): break
            time.sleep(0.05)
        tw.make_ready(ports[0], tw.UUID)
        for i in down: ws[i].kill(); ws[i].wait()
        live = [i for i in range(3) if i not in down]
        open(flag, "w").write(str(delay))
        t0 = time.time()
        nr = [] if FAILOVER else [tw.ask(ports[live[k % len(live)]], f"NOTREADY {tw.UUID} 0 after={tw.AFTER}", 10) for k in range(5)]
        nr_s = time.time() - t0
        prim.answering = False
        deg = "skipped" if NODEG else tw.ask(ports[live[0]], f"DEGRADE {tw.UUID} 0 after={tw.AFTER}", 10)
        t1 = time.time()
        while time.time() < t1 + 8 and sb.promotes == 0: time.sleep(0.05)
        slow_promotes = sb.promotes
        open(flag, "w").write("0")
        t2 = time.time()
        while time.time() < t2 + 20 and sb.promotes == 0: time.sleep(0.05)
        after = round(time.time() - t2, 2) if sb.promotes else None
        for i in live: tw.ask(ports[i], f"SYNCED {tw.UUID} 999")
        states = [tw.state_of(f"{work}/w{i}/state") for i in live]
        agree = sum(s == max(states, key=lambda s: int(s[0])) for s in states)
        kinds = sorted({(r or "None").split(" v=")[0] for r in nr})
        return (f"delay {delay} ms/fsync, slow {sorted(slow)}, down {sorted(down)}: NOTREADY x5 -> {kinds} in {nr_s:.1f}s; "
                f"DEGRADE -> {deg}; PROMOTEs while slow (8 s): {slow_promotes}; after fast: "
                f"{'PROMOTE in ' + str(after) + ' s' if after is not None else 'none in 20 s'}; total PROMOTEs {sb.promotes}; "
                f"{agree}/{len(live)} live witnesses agree, state {max(states, key=lambda s: int(s[0]))}")
    finally:
        for w in ws:
            if w.poll() is None: w.kill()
            w.wait()
        prim.stop = sb.stop = True
        shutil.rmtree(work, ignore_errors=True)
base = sys.argv[2]
NODEG = len(sys.argv) > 3  # "nodegrade": no DEGRADE; "failover": no NOTREADY (it blocks a failover) and no DEGRADE
FAILOVER = sys.argv[3:] == ["failover"]
CELLS = [(d, sl, dn) for d in (0, 130, 170) for sl, dn in (({0, 1, 2}, set()), ({0}, set()), ({1, 2}, {0}), ({1}, {0}))]
if FAILOVER: CELLS = [(d, sl, dn) for d in (130, 170) for sl, dn in (({0, 1, 2}, set()), ({0}, set()), ({1, 2}, {0}), ({1}, {0}))]
elif NODEG: CELLS = [(130, {0, 1, 2}, set()), (130, {1}, {0}), (170, {0}, set()), (170, {1}, {0})]
for delay, slow, down in CELLS:
    print(cell(delay, slow, down, base), flush=True)
