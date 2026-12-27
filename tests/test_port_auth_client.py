"""Port authentication, slice S3 (docs/PORT_AUTHENTICATION_DESIGN.md 5.7, 13):
mutual TLS on the client port and the C++ clients.

  C1 port       a TLS node with --port: a client and an operator certificate
                create and read an account; plain TCP, no certificate, a
                self-signed one, another CA, another cluster, an expired one,
                two URI names, a member, no ALPN and a wrong ALPN get no byte
  C2 clients    net_bench over TLS creates, runs and verifies; without
                --tls-dir it gets nothing from the TLS port
  C3 dialer     net_bench dialing a client port answered by an operator,
                client or other-cluster certificate sends no frame byte
  C4 failover   net_bench with a session over TLS runs through a SIGKILL of
                the primary of a witnessed TLS pair and verifies every
                acknowledged write"""
import collections
import glob
import os
import shutil
import signal
import socket
import ssl
import struct
import subprocess
import sys
import tempfile
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_listen_exposure as lx  # noqa: E402
import test_port_auth as pa  # noqa: E402
import test_port_auth_admin as pb  # noqa: E402
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "bench"))
import tls_cost  # noqa: E402

SERVER, BENCH = pa.SERVER, os.path.join(pa.BUILD, "net_bench")
CLIENT = "snc-client/1"
CREATE, EXEC, ACCOUNT, OP_GET_BALANCE = 2, 1, 256, 1006


def frame(kind, op, target=b"\0" * 16, args=b""):
    return struct.pack("<IBBHIIQ16sQ", 48 + len(args), kind, 0, 0, op, 0, 1, target, 0) + args


def tls_request(port, d, data, alpn=CLIENT, timeout=5.0):
    """(status, id bytes, body) of one request, or None when refused."""
    raw = socket.create_connection(("127.0.0.1", port), timeout=timeout)
    try:
        s = pa.client_ctx(d, alpn).wrap_socket(raw)
        s.sendall(data)
        buf = b""
        while len(buf) < 48 or len(buf) < struct.unpack_from("<I", buf, 0)[0]:
            b = s.recv(65536)
            if not b:
                return None
            buf += b
        length, _, _, status = struct.unpack_from("<IBBH", buf, 0)
        return status, buf[24:40], buf[48:length]
    except (ssl.SSLError, OSError):
        return None
    finally:
        raw.close()


def account(email):
    return struct.pack("<qQBB6s64s96s", 1000, 1, len(email), 1, b"", email, b"n")


def bench(args, d, timeout=60):
    tls = ["--tls-dir", d, "--cluster-name", "lab"] if d else []
    return subprocess.run([BENCH, *map(str, args), *tls], capture_output=True, text=True, timeout=timeout)


def node(pr, work, ca, name, port, extra=()):
    (w,) = lx.free_ports(1)
    peers = pa.witnesses(pr, work, ca, ["w1"], [w])
    lease = ["--leases", peers, "--lease-authority", pa.authority(peers, ca.issue("operator", "lease-op"))]
    pr.start(name, [SERVER, "--shards", 2, "--objects", 10000, "--data-dir", f"{work}/{name}", "--port", port,
                    *extra] + lease + pa.tls_args(ca.issue("member", name)))
    lx.wait(lambda: port in lx.listening() and port + 1 in lx.listening(), f"{name} client ports")


def shared_cpu(pid):
    """Threads pinned to one CPU that another such thread also has (a shard's
    CPU taken by the handshake thread)."""
    seen = []
    for t in os.listdir(f"/proc/{pid}/task"):
        with open(f"/proc/{pid}/task/{t}/comm") as f:
            if f.read().startswith("iou-"):
                continue
        with open(f"/proc/{pid}/task/{t}/status") as f:
            cpus = f.read().split("Cpus_allowed_list:")[1].split()[0]
        if cpus.isdigit():
            seen.append(cpus)
    return len(seen) - len(set(seen))


def c1_port(work):
    pr = lx.Procs(work)
    ca = pa.CA(work)
    try:
        (p,) = lx.free_ports(1, span=2)
        node(pr, work, ca, "node-a", p)
        app, op = ca.issue("client", "app1"), ca.issue("operator", "op1")
        r = tls_request(p, app, frame(CREATE, ACCOUNT, args=account(b"a@x")))
        assert r and r[0] == 0, r
        for d in (app, op):
            got = tls_request(p + 1, d, frame(EXEC, OP_GET_BALANCE, r[1]))
            assert got and got[0] == 0 and struct.unpack_from("<q", got[2])[0] == 1000, got
        bad = pb.refusals(work, ca)
        del bad["client role"]
        bad["member"] = ca.issue("member", "node-b")
        probe = frame(EXEC, OP_GET_BALANCE, r[1])
        for what, d in bad.items():
            assert tls_request(p, d, probe) is None, f"{what} was answered"
        assert tls_request(p, app, probe, alpn=None) is None, "no ALPN was answered"
        assert tls_request(p, app, probe, alpn="snc-admin/1") is None, "wrong ALPN was answered"
        with socket.create_connection(("127.0.0.1", p), 3) as s:
            s.settimeout(3)
            s.sendall(probe)
            try:
                got = s.recv(100)
            except OSError:
                got = b""
        assert got == b"", f"plain TCP got {got!r}"
        assert tls_request(p, app, probe) is not None, "the node stopped answering"
        assert shared_cpu(pr.ps[0].pid) == 0, "a thread shares a shard's CPU (the handshake thread must not)"
        print(f"  C1: client and operator answered over TLS on both shards; {len(bad) + 3} refusals got no byte;"
              " handshakes ran off the shards' CPUs")
    finally:
        pr.stop()


def c2_clients(work):
    pr = lx.Procs(work)
    ca = pa.CA(work)
    try:
        (p,) = lx.free_ports(1, span=2)
        node(pr, work, ca, "node-a", p)
        app = ca.issue("client", "app")
        r = bench(["--port", p, "--objects", 2000, "--seconds", 1, "--transfer", 30, "--verify"], app)
        assert r.returncode == 0, r.stdout + r.stderr
        plain = bench(["--port", p, "--objects", 100, "--seconds", 0.2], None, timeout=30)
        assert plain.returncode != 0, plain.stdout
        print(f"  C2: net_bench over TLS ran and verified; without --tls-dir it failed ({plain.stderr.strip()[:60]})")
    finally:
        pr.stop()


def c3_dialer(work):
    ca = pa.CA(work)
    other = pa.CA(work, cluster="lab2", sub="lab2")
    shutil.copy(f"{ca.dir}/ca.key", f"{other.dir}/ca.key")
    shutil.copy(f"{ca.dir}/ca.pem", f"{other.dir}/ca.pem")
    app = ca.issue("client", "app")
    cases = [("operator", ca.issue("operator", "x")), ("client", ca.issue("client", "y")),
             ("other cluster", other.issue("member", "node-a")), ("control: member", ca.issue("member", "node-a"))]
    for what, d in cases:
        (p,) = lx.free_ports(1)
        fake = pa.FakeServer(p, d, CLIENT)
        try:
            bench(["--port", p, "--objects", 10, "--seconds", 0.2], app, timeout=5)
        except subprocess.TimeoutExpired:
            pass  # the control waits for a TOPOLOGY answer the fake never sends
        finally:
            fake.close()
        if what.startswith("control"):
            assert fake.got, "the control got no frame: the test proves nothing"
        else:
            assert fake.got == b"", f"{what}: net_bench sent {len(fake.got)} bytes"
    print(f"  C3: net_bench sent nothing to {len(cases) - 1} wrong servers; the control got its TOPOLOGY")


def c5_flood(work):
    """Duet F1 on #357: new clients get in while eight addresses flood the
    client ports with silent TCP and ClientHellos."""
    pr = lx.Procs(work)
    ca = pa.CA(work)
    stop, count = threading.Event(), dict.fromkeys(("attempts", "errors", "hellos", "hello_errors", "connected"), 0)
    fl = []
    try:
        (p,) = lx.free_ports(1, span=2)
        node(pr, work, ca, "node-a", p)
        app = ca.issue("client", "app1")
        r = tls_request(p, app, frame(CREATE, ACCOUNT, args=account(b"f@x")))
        assert r and r[0] == 0, r
        probe = frame(EXEC, OP_GET_BALANCE, r[1])
        fl = [threading.Thread(target=tls_cost.flood, args=([p, p + 1], stop, count)) for _ in range(2)]
        for f in fl:
            f.start()
        time.sleep(3)
        got = sum(tls_request(p + i % 2, app, probe) is not None for i in range(20))
        assert count['attempts'] > 1000, f"the flood made only {count['attempts']} connection attempts"
        assert got == 20, f"{got} of 20 new clients answered during the flood"
        print(f"  C5: 20 of 20 new clients answered while {count['attempts']} flood connection attempts came from 8 addresses")
    finally:
        stop.set()
        for f in fl:
            f.join()
        pr.stop()


def c4_failover(work):
    pr = lx.Procs(work)
    ca = pa.CA(work)
    try:
        wp, adm_a, adm_b, repl_b, seed_a, seed_b, op, a, cp = pb.pair(pr, work, ca, client=True)
        app = ca.issue("client", "app")
        r = bench(["--port", cp[0], "--objects", 300, "--seconds", 0.5], app)
        assert r.returncode == 0, r.stdout + r.stderr
        run = subprocess.Popen([BENCH, "--port", str(cp[0]), "--endpoint", f"127.0.0.1:{cp[1]}", "--session",
                                "--objects", "300", "--seconds", "8", "--transfer", "30", "--verify",
                                "--tls-dir", app, "--cluster-name", "lab"],
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        time.sleep(3)
        node_a = next(x for x in pr.ps if x.args[:3] == a[:3] and x.poll() is None)
        node_a.send_signal(signal.SIGKILL)
        node_a.wait()
        lx.wait(lambda: pb.fields(pb.admin(adm_b, "HEALTH", op)).get("role") == "p", "node-b promoted", 30)
        pr.start("a2", a)  # node b answers writes once node a is back
        out = run.communicate(timeout=90)[0]
        assert run.returncode == 0, out
        fo = int(out.split("failovers ")[1].split()[0])
        assert fo >= 1, out
        h = pb.fields(pb.admin(adm_b, "HEALTH", op))
        assert h.get("term") == "1", h
        print(f"  C4: net_bench with a session over TLS failed over {fo} time(s) to node-b at term 1 and verified")
    finally:
        pr.stop()


CASES = {"c1": c1_port, "c2": c2_clients, "c3": c3_dialer, "c4": c4_failover, "c5": c5_flood}


def dump_logs(work):
    for path in sorted(glob.glob(os.path.join(work, "**", "*.log"), recursive=True)):
        try:
            with open(path, errors="replace") as f:
                tail = collections.deque(f, maxlen=80)
        except OSError as e:
            print(f"--- {os.path.relpath(path, work)}: unreadable ({e})")
            continue
        print(f"--- {os.path.relpath(path, work)} (last {len(tail)} lines)")
        print("".join(tail), end="")


def main():
    pick = sys.argv[2:] or list(CASES)
    for name in pick:
        work = tempfile.mkdtemp(prefix=f"snc-pa3-{name}-")
        try:
            CASES[name](work)
        except BaseException:
            try:
                dump_logs(work)
            except Exception as e:  # the case's own failure is the one to report
                print(f"--- log dump failed: {e!r}")
            raise
        finally:
            if os.environ.get("SNC_KEEP"):
                print(f"kept {work}")
            else:
                shutil.rmtree(work, ignore_errors=True)
    print("test_port_auth_client: ok")


if __name__ == "__main__":
    main()
