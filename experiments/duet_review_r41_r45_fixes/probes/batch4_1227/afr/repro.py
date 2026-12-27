#!/usr/bin/env python3
"""python3 repro.py <checkout with build/> [near|backlog|create|client|client_one|client_few|few|together|race ...]: does a primary without authority answer a resend?
near     a resent create next to an object of the same shard, against controls that take the normal path
backlog  more than 1,024 follow-ups stuck on the cut-off primary: resends seen there, and resends applied only on the new one
create   the same with a create
client   the same with the project's own net::Client (client.cpp) and node 0 rejoined; one: a caller with one account; few: control
race     sequenced near-creates under way while the primary is cut off; every create it confirms must be on the new primary"""
import os, re, signal, socket, struct, subprocess, sys, tempfile, threading, time
B = sys.argv[1]
names = sys.argv[2:] or ["near", "backlog", "client", "client_one", "client_few", "few", "together", "race"]
sys.argv = ["x", B + "/build", "none"]
sys.path.insert(0, os.environ.get("TESTS", B + "/tests"))  # TESTS: the helpers, for a build older than them
import test_fail_closed as fc, test_health as th, test_two_copy as tc
SEQ, REPLAYED = 4, 4
NAME = {0: "OK", 9: "E_OVERLOADED", 11: "E_STANDBY", 12: "E_STALE", 13: "E_REPLAYED_OLD", 20: "E_SESSION_EXPIRED"}
NEW = struct.pack("<qQBB6s64s96s", 0, 1, 1, 1, b"", b"e", b"n")


def frame(kind, op, target, body, flags=0, rid=1):
    return struct.pack("<IBBHIIQ16sQ", 48 + len(body), kind, flags, 0, op, 0, rid, target, 0) + body


def ask(port, data, timeout=1.0):
    """(status, replayed, id), or None if unanswered in time."""
    try:
        with socket.create_connection(("127.0.0.1", port), timeout) as s:
            s.settimeout(timeout)
            s.sendall(data)
            h = b""
            while len(h) < 48:
                c = s.recv(4096)
                if not c:
                    return None
                h += c
    except OSError:
        return None
    _, _, fl, st = struct.unpack_from("<IBBH", h, 0)
    return NAME.get(st, st), bool(fl & REPLAYED), h[24:40]


def near(port, s, seq, oid, timeout=1.0):
    if s is None:
        return ask(port, frame(2, fc.ACCOUNT, fc.oid_bytes(oid), NEW), timeout)
    return ask(port, frame(2, fc.ACCOUNT, fc.oid_bytes(oid), s.id + struct.pack("<Q", seq) + NEW, SEQ), timeout)


def dep(port, s, seq, oid, timeout=1.0):
    return ask(port, frame(1, fc.OP_DEPOSIT, fc.oid_bytes(oid), s.id + struct.pack("<QqQ", seq, 1, 0), SEQ), timeout)


def text(b):
    hi, lo = struct.unpack("<QQ", b)
    return f"{hi:016x}{lo:016x}"


def show(a):
    return "no answer" if a is None else str(a[0]) + (" replayed" if a[1] else "")


def undurable(port, oid):
    """The balance in memory, without waiting for a second copy (kReqAllowUndurable)."""
    with socket.create_connection(("127.0.0.1", port), 3) as c:
        c.settimeout(3)
        c.sendall(frame(1, fc.OP_GET_BALANCE, fc.oid_bytes(oid), b"", 1))
        b = b""
        while len(b) < 56:
            b += c.recv(4096) or sys.exit("closed")
        return struct.unpack_from("<q", b, 48)[0]


def cut(pr):
    for x in pr.proxies:
        x.cut()


def lapsed(pr, oid):
    """Node 0 has no authority: the normal path refuses."""
    fc.wait(lambda: ask(pr.cli[0], frame(1, fc.OP_GET_BALANCE, fc.oid_bytes(oid), b""))[0] == "E_STALE", "lease over")


def t_near(pr):
    A, N = pr.cli
    oid = fc.create_here(A)
    s1, s2 = tc.Session(A), tc.Session(A)
    first = near(A, s1, 1, oid, 5)
    print("healthy: near-create", show(first), "| deposit", show(dep(A, s2, 1, oid, 5)))
    cut(pr)
    late = near(A, s1, 2, oid, .2)  # logged on node 0 only
    lapsed(pr, oid)
    print("cut off, no lease:")
    print("  resend of the durable near-create:", show(near(A, s1, 2, oid)) if late else show(None), "(seq 2, one copy)")
    print("  deposit resend (normal path):", show(dep(A, s2, 1, oid)))
    print("  create without a neighbour (normal path):",
          show(ask(A, frame(2, fc.ACCOUNT, bytes(16), s2.id + struct.pack("<Q", 1) + NEW, SEQ))))
    s3 = tc.Session.__new__(tc.Session); s3.id = s1.id
    old = near(A, s1, 1, oid)
    print("  resend of seq 1, older than the session's last:", show(old))
    assert pr.wait_promoted(20)
    print("node 1 promoted; it holds the confirmed create:", fc.balance(N, text(first[2]))[0] == fc.OK)
    print("  the one-copy create, asked again on node 0 for 3 s:", show(near(A, s1, 2, oid, 3)))


def t_near_same(pr):
    A, N = pr.cli
    oid = fc.create_here(A)
    s = tc.Session(A)
    first = near(A, s, 1, oid, 5)
    cut(pr); lapsed(pr, oid)
    r = near(A, s, 1, oid)
    print("cut off, no lease: resend of a create durable on two copies:", show(r), "| same id:", r and r[2] == first[2])
    assert pr.wait_promoted(20)
    r = near(A, s, 1, oid)
    print("node 1 promoted: node 0 still answers:", show(r), "| node 1 holds it:", fc.balance(N, text(first[2]))[0] == fc.OK)


def t_backlog(pr, both=True, first=.2, client=False, one=False, then=None):
    """One shard starts at most 1,024 exchanges, so the backlog passes 1,024 only with follow-ups of the other shard's:
    transfers both ways, and shard 0's replication link lost `first` seconds before everything else. Controls: transfers one
    way (few); all links lost together (together)."""
    A, N = pr.cli
    src, far = fc.create_here(A), fc.create_here(A + 1)
    mk = lambda p, o: [text(ask(p, frame(2, fc.ACCOUNT, fc.oid_bytes(o), NEW), 5)[2]) for _ in range(30)]
    here, there = mk(A, src), mk(A + 1, far)
    assert all(fc.deposit(A, i, 1000000) == fc.OK for i in here) and all(fc.deposit(A + 1, i, 1000000) == fc.OK for i in there)
    seen, x = tc.Session(A), tc.Session(A)
    assert dep(A, seen, 1, src, 5)[0] == "OK" and dep(A, x, 1, src, 5)[0] == "OK"
    stop = threading.Event()

    def load(port, froms, to):
        c = socket.create_connection(("127.0.0.1", port), 2)
        c.settimeout(.02)
        body = fc.oid_bytes(to) + struct.pack("<qQ", 1, 1)
        burst = b"".join(frame(1, fc.OP_TRANSFER, fc.oid_bytes(i), body) for i in froms for _ in range(10))
        while not stop.is_set():
            try:
                c.sendall(burst)
                while len(c.recv(1 << 20)):
                    pass
            except OSError:
                pass
    if client:
        c = subprocess.Popen([CLIENT, str(A), str(N), src, src if one else far, str(fc.OP_DEPOSIT)], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                             text=True)
    ts = [threading.Thread(target=load, args=(A, here[:3] if first else here, there[0] if client else far))]
    if both:
        ts.append(threading.Thread(target=load, args=(A + 1, there, here[0] if client else src)))
    for t in ts: t.start()
    time.sleep(.5)
    if first:
        pr.proxies[3].cut()
        time.sleep(first)
    cut(pr)
    time.sleep(1.5)
    stop.set()
    for t in ts: t.join()
    print("cut off, no lease,", " ".join(w for w in th.ask(pr.adm[0], "RESOURCES", 3)[0].split() if w[:5] in ("emits", "waite")))
    if client:
        return finish(pr, c, src, None if one else far)
    if then:
        return then(pr, src)
    probe = frame(1, 0, bytes(16), b"")
    print("  a read (normal path):", show(ask(A, frame(1, fc.OP_GET_BALANCE, fc.oid_bytes(src), b""))))
    print("  net::Client's is-this-the-primary probe:", show(ask(A, probe)))
    print("  resend of a durable deposit:", show(dep(A, seen, 1, src)))
    print("  a new deposit, never applied anywhere:", show(dep(A, seen, 2, src)))
    assert pr.wait_promoted(20)
    fc.wait(lambda: ask(N, probe), "node 1 answers")
    time.sleep(1)
    old = undurable(N, here[0])
    r = dep(N, x, 2, here[0], 1)
    print("node 1 promoted. deposit seq 2 sent there:", show(r), "; balance there went up by", undurable(N, here[0]) - old)
    r = dep(A, x, 2, here[0])
    print("the same request resent to node 0:", show(r))
    if r and r[0] == "E_OVERLOADED" and not r[1]:
        dep(N, x, 3, here[0], 1)  # docs/RETRIES.md: a plain refusal is sent again as a new request
        print("sent again as a new request, as the protocol says: balance on node 1 went up by", undurable(N, here[0]) - old,
              "for ONE deposit")


def settled(port, oid):
    """The balance, asked again while the node refuses for load; any other refusal is fatal."""
    while True:
        st, b = fc.balance(port, oid)
        if st == fc.OK:
            return b
        print("  balance read refused:", NAME.get(st, st))
        assert st == 9
        time.sleep(.5)


def finish(pr, c, src, far):
    """Node 0 stays cut off for 13 s, is restarted as node 1's standby, and the caller finishes against node 1."""
    N = pr.cli[1]
    assert pr.wait_promoted(20)
    time.sleep(2)
    p = frame(1, 0, bytes(16), b"")
    print("  the client's primary probe: node 0", show(ask(pr.cli[0], p)), "| node 1", show(ask(N, p)))
    time.sleep(11)
    pr.nodes[0].signal(signal.SIGKILL)
    for x in pr.proxies:
        x.heal()
    pr.rejoin(0)
    fc.wait(lambda: ask(N, frame(1, fc.OP_GET_BALANCE, fc.oid_bytes(src), b""), 2), "node 1 has its standby", 60)
    out = c.communicate("x", 60)[0].strip()
    n = int(re.search(r"applied=(\d+)", out)[1])
    got = settled(N, src) + (settled(N, far) - 1000000 if far else 0) - 1000002  # the opening balance and two deposits before the caller started
    print(f"  net::Client: {out}\n  deposits the caller made: {n}; deposits in the balance, on two copies: {got}; extra: {got - n}")


def build_client():
    out = tempfile.mkdtemp(prefix="snc-client-") + "/net_bench"  # the name tls_suite.sh knows a client by
    subprocess.run(["g++", "-std=c++20", "-O1", "-I" + B + "/include", "-o", out, __file__.rsplit("/", 1)[0] + "/client.cpp",
                    B + "/build/libsnc_core.a", B + "/build/libsnc_tls.a", "/home/user/openssl-3.5.10/lib/libssl.a",
                    "/home/user/openssl-3.5.10/lib/libcrypto.a", "-luring", "-lxxhash", "-lmimalloc", "-lpthread", "-ldl"], check=True)
    return out


def rejoined(pr, src):
    pr.nodes[0].signal(signal.SIGKILL)
    for x in pr.proxies:
        x.heal()
    pr.rejoin(0)
    fc.wait(lambda: (ask(pr.cli[1], frame(1, fc.OP_GET_BALANCE, fc.oid_bytes(src), b""), 2) or [0])[0] == "OK", "two copies again", 60)


def creates(pr, src):
    A, N = pr.cli
    s = tc.Session.__new__(tc.Session)
    s.id = pr.session
    assert pr.wait_promoted(20)
    fc.wait(lambda: ask(N, frame(1, 0, bytes(16), b"")), "node 1 answers")
    time.sleep(1)
    print("  create seq 1 on node 1:", show(near(N, s, 1, src)), "| the same request at node 0:", show(near(A, s, 1, src)))
    r = near(A, s, 1, src)
    if r[0] != "E_OVERLOADED" or r[1]:
        return
    rejoined(pr, src)
    a = near(N, s, 1, src, 10)
    for seq in range(2, 200):  # a plain refusal is sent again as a new request, here too while node 1 drains
        b = near(N, s, seq, src, 10)
        if b and b[0] != "E_OVERLOADED":
            break
        time.sleep(.2)
    print("  two copies again. seq 1:", show(a), "| sent as new:", show(b), "| objects for ONE create:",
          sum(fc.balance(N, text(i))[0] == fc.OK for i in {x[2] for x in (a, b) if x[0] == "OK"}))


def t_create(pr):
    pr.session = tc.Session(pr.cli[0]).id
    t_backlog(pr, first=GAP, then=creates)


def t_client(pr):
    t_backlog(pr, first=GAP, client=True)


def t_client_one(pr):
    t_backlog(pr, client=True, one=True)


def t_client_few(pr):
    t_backlog(pr, False, client=True)


def t_few(pr):
    t_backlog(pr, False)


def t_together(pr):
    t_backlog(pr, True, 0)


def t_race(pr):
    A, N = pr.cli
    oid = fc.create_here(A)
    ss = [tc.Session(A) for _ in range(12)]
    ok, stop, late = [], threading.Event(), []
    def run(s):
        seq = 1
        while not stop.is_set():
            r = near(A, s, seq, oid, .3)
            if r and r[0] == "OK":
                ok.append(r[2])
                if t_cut and time.time() > t_cut[0]:
                    late.append(r[2])
                    if r[1]:
                        time.sleep(.02)
                        if time.time() > t_cut[0] + 1.2:
                            continue  # keep resending the same one
                seq += 1
    t_cut = []
    ts = [threading.Thread(target=run, args=(s,)) for s in ss]
    for t in ts: t.start()
    time.sleep(.6)
    cut(pr); t_cut.append(time.time())
    assert pr.wait_promoted(20)
    time.sleep(1); stop.set()
    for t in ts: t.join()
    missing = [i for i in set(ok) if fc.balance(N, text(i))[0] != fc.OK]
    print(f"{len(set(ok))} creates confirmed by node 0, {len(late)} answers after the cut; missing on node 1: {len(missing)}")
    assert not missing


GAP = float(os.environ.get("GAP", ".2"))  # seconds between the two link losses; 0: unarranged, the odds of a plain cut
CLIENT = build_client() if any(n.startswith("client") for n in names) else None
for name in names:
    for f in {"near": (t_near_same, t_near), "backlog": (t_backlog,), "create": (t_create,), "client": (t_client,), "client_one": (t_client_one,), "client_few": (t_client_few,), "few": (t_few,), "together": (t_together,) * 3, "race": (t_race,) * 4}[name]:
        p = th.Pair(proxied=True)
        try:
            print("==", f.__name__[2:], flush=True)
            f(p)
        finally:
            p.stop()
