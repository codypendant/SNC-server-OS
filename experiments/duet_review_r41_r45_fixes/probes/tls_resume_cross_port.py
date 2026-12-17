import os, sys, socket, ssl, struct, time
T = "/home/user/wt357f/tests"
sys.path.insert(0, T)
import test_listen_exposure as lx
import test_port_auth as pa
import test_port_auth_client as pc
import tempfile

def dial(port, ctx, data, session=None, timeout=5.0):
    raw = socket.create_connection(("127.0.0.1", port), timeout=timeout)
    try:
        s = ctx.wrap_socket(raw, session=session)
        s.sendall(data)
        got = b""
        t0 = time.time()
        while time.time() - t0 < timeout:
            try:
                b = s.recv(65536)
            except (ssl.SSLError, OSError) as e:
                return ("err:" + type(e).__name__, s.session_reused, s.session)
            if not b:
                break
            got += b
            if data.endswith(b"\n") and got.endswith(b"\n"):
                break
            if not data.endswith(b"\n") and len(got) >= 48 and len(got) >= struct.unpack_from("<I", got, 0)[0]:
                break
        return (got[:60], s.session_reused, s.session)
    except (ssl.SSLError, OSError) as e:
        return ("hs-err:" + str(e)[:80], None, None)
    finally:
        raw.close()

work = tempfile.mkdtemp(prefix="resprobe-")
pr = lx.Procs(work)
ca = pa.CA(work)
try:
    p, ap = lx.free_ports(2, span=2)
    pr.start("node-a", [pa.SERVER, "--shards", 2, "--objects", 10000, "--data-dir", f"{work}/node-a", "--port", p,
                        "--admin-port", ap] + pa.tls_args(ca.issue("member", "node-a")))
    lx.wait(lambda: p in lx.listening() and ap in lx.listening(), "ports")
    app, op = ca.issue("client", "app1"), ca.issue("operator", "op1")
    req = pc.frame(pc.CREATE, pc.ACCOUNT, args=pc.account(b"a@x"))
    # Control 1: client ticket resumes on the client port.
    cctx = pa.client_ctx(app, "snc-client/1"); cctx.set_alpn_protocols(["snc-client/1","snc-admin/1"])
    r1 = dial(p, cctx, req); r2 = dial(p, cctx, req, session=r1[2])
    print("client full:", r1[0][:8], "resumed:", r2[1], "reply len", len(r2[0]) if isinstance(r2[0], bytes) else r2[0])
    # Control 2: operator ticket resumes on admin port.
    octx = pa.client_ctx(op, "snc-admin/1")
    a1 = dial(ap, octx, b"HEALTH\n"); a2 = dial(ap, octx, b"HEALTH\n", session=a1[2])
    print("admin op full:", a1[0][:30], "resumed:", a2[1], a2[0][:30])
    # Attack: client cert's ticket from the client port offered on the admin port.
    cactx = cctx
    x = dial(ap, cactx, b"HEALTH\n", session=r1[2] if r2[2] is None else r2[2])
    print("client ticket on admin port:", x[0] if not isinstance(x[0], bytes) else (x[0][:30] or b"<closed, no bytes>"), "resumed:", x[1])
    # Control 3: client cert full handshake on admin port.
    y = dial(ap, cactx, b"HEALTH\n")
    print("client full on admin port:", y[0] if not isinstance(y[0], bytes) else (y[0][:30] or b"<closed, no bytes>"))
finally:
    pr.stop()
