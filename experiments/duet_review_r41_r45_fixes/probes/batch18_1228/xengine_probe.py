# Same inputs on one engine (BUILD argv[1]; argv[2] tests dir):
# 1) create, two refused creates, create; restart; create: IDs, AUDIT, refused statuses.
# 2) refused create with a bad type and with oversized args.
# 3) a lease authority that accepts and never answers: how long a start takes, exit code.
import sys, tempfile, shutil, struct, socket, signal, subprocess, time, threading
sys.path.insert(0, sys.argv[2]); sys.argv = [sys.argv[0], sys.argv[1]]
import test_server_cli as t
fc, se = t.fc, t.se
work = tempfile.mkdtemp(prefix="duet820-x-", dir="/tmp/duet820")
auth = t.witness_state.Authority(t.BUILD, work)
out = []
try:
    (base,), (admin,) = t.free_ports(1), t.free_ports(1)
    args = ["--shards", "1", "--port", str(base), "--data-dir", f"{work}/d", "--admin-port", str(admin), *auth.args]
    node = t.Node(args)
    fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin")
    a = fc.create_here(base)
    for bal, el in (-1, 1), (0, 65):
        st, _, oid, body = fc.request(base, 2, fc.ACCOUNT, bytes(16), struct.pack("<qQBB6s64s96s", bal, 1, el, 1, b"", b"e", b"n"))
        out.append(f"refused({bal},{el}) st={st} oid={oid.hex()} body={body!r}")
    st, _, oid, body = fc.request(base, 2, 999, bytes(16), b"x")
    out.append(f"badtype st={st} oid={oid.hex()}")
    st, _, oid, body = fc.request(base, 2, fc.ACCOUNT, bytes(16), b"x" * 5000)
    out.append(f"bigargs st={st} oid={oid.hex()}")
    b = fc.create_here(base)
    out.append(f"A={a} B={b} AUDIT={fc.ask(admin,'AUDIT')}")
    node.stop(signal.SIGTERM)
    node = t.Node(args)
    fc.wait(lambda: fc.ask(admin, "HEALTH", 1), "admin")
    c = fc.create_here(base)
    out.append(f"after restart C={c} AUDIT={fc.ask(admin,'AUDIT')} balA={fc.balance(base,a)} balB={fc.balance(base,b)}")
    node.stop(signal.SIGTERM)
    # silent authority
    ls = socket.socket(); ls.bind(("127.0.0.1", 0)); ls.listen(64); port = ls.getsockname()[1]
    held = []
    stop = False
    def acc():
        ls.settimeout(0.2)
        while not stop:
            try: held.append(ls.accept()[0])
            except OSError: pass
    th = threading.Thread(target=acc, daemon=True); th.start()
    t0 = time.time()
    got = subprocess.run([se.SERVER, "--shards", "1", "--data-dir", f"{work}/silent", "--leases", f"127.0.0.1:{port}", *auth.args[2:]], capture_output=True, timeout=120)
    out.append(f"silent authority: rc={got.returncode} took={time.time()-t0:.2f}s connections={len(held)} err={got.stderr[-200:]!r}")
    stop = True; th.join()
    # two members, both down
    (p1,), (p2,) = t.free_ports(1), t.free_ports(1)
    t0 = time.time()
    got = subprocess.run([se.SERVER, "--shards", "1", "--data-dir", f"{work}/two", "--leases", f"127.0.0.1:{p1},127.0.0.1:{p2}", *auth.args[2:]], capture_output=True, timeout=120)
    out.append(f"two down members: rc={got.returncode} took={time.time()-t0:.2f}s err={got.stderr[-160:]!r}")
finally:
    auth.stop(); shutil.rmtree(work, ignore_errors=True)
print("\n".join(out))
