#!/usr/bin/env python3
"""TLS at its edges, the same on both engines: what a server and a witness say to each certificate, key, CA and name that
they do not take, and what a peer sees on the wire (docs/PORT_AUTHENTICATION_DESIGN.md).

Usage: test_tls_edges.py BUILD [CASE...]
"""
import os
import shutil
import socket
import ssl
import struct
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor

import test_listen_exposure as lx
import test_port_auth as pa

KEY = "DIR/key.pem: readable by group or others (chmod 600)"


def case_starts(work):
    """A start with a certificate, key, CA or name that is not right says which file is wrong, and how."""
    ca, other = pa.CA(work), pa.CA(work, sub="other")
    now = time.time()
    good, long = ca.issue("member", "node-a"), "n" * 63
    uri = "URI:snc://lab/member/"

    def changed(name, change):
        d = os.path.join(work, name)
        shutil.copytree(good, d)
        change(d)
        return d

    def put(file):
        return lambda d: open(f"{d}/{file}", "w").write("x\n")

    bad_uri = "DIR/cert.pem: malformed URI name snc://lab/"
    dirs = {
        "good": (good, None),
        "group": (changed("group", lambda d: os.chmod(f"{d}/key.pem", 0o640)), KEY),
        "others": (changed("others", lambda d: os.chmod(f"{d}/key.pem", 0o604)), KEY),
        "no-ca": (changed("no-ca", lambda d: os.remove(f"{d}/ca.pem")), "DIR/ca.pem: No such file or directory"),
        "no-cert": (changed("no-cert", lambda d: os.remove(f"{d}/cert.pem")), "DIR/cert.pem: No such file or directory"),
        "no-key": (changed("no-key", lambda d: os.remove(f"{d}/key.pem")), "DIR/key.pem: No such file or directory"),
        "bad-ca": (changed("bad-ca", put("ca.pem")), "DIR/ca.pem: not a CA certificate"),
        "bad-cert": (changed("bad-cert", put("cert.pem")), "DIR/cert.pem: not a certificate"),
        "bad-key": (changed("bad-key", put("key.pem")), "DIR/key.pem: not a key"),
        "other-key": (changed("other-key", lambda d: shutil.copy(f"{other.issue('member', 'k')}/key.pem", f"{d}/key.pem")),
                      ("DIR/key.pem: not a key", "DIR/key.pem: does not match DIR/cert.pem")),
        "other-ca": (changed("other-ca", lambda d: shutil.copy(f"{other.dir}/ca.pem", f"{d}/ca.pem")),
                     ("DIR/cert.pem: unable to get local issuer certificate against DIR/ca.pem",
                      "DIR/cert.pem: invalid peer certificate: BadSignature against DIR/ca.pem")),
        "early": (ca.sign("early", uri + "a", pa.stamp(now + 3600), pa.stamp(now + 7200)), "DIR/cert.pem: is not valid yet"),
        "late": (ca.sign("late", uri + "a", pa.stamp(now - 7200), pa.stamp(now - 3600)), "DIR/cert.pem: has expired"),
        "client": (ca.issue("client", "app"), "DIR/cert.pem: a client certificate, not one this program uses"),
        "operator": (ca.issue("operator", "op"), "DIR/cert.pem: a operator certificate, not one this program uses"),
        "two": (ca.sign("two", f"{uri}a,{uri}b"), "DIR/cert.pem: the certificate has 2 URI names, not one"),
        "none": (ca.sign("none", "DNS:node-a"), "DIR/cert.pem: the certificate has 0 URI names, not one"),
        "scheme": (ca.sign("scheme", "URI:https://lab/member/a"), "DIR/cert.pem: URI name https://lab/member/a is not snc://"),
        "long": (ca.sign("long", uri + long), None),
        "longer": (ca.sign("longer", f"{uri}{long}n"), f"{bad_uri}member/{long}n"),
        "upper": (ca.sign("upper", uri + "Node"), bad_uri + "member/Node"),
        "deep": (ca.sign("deep", uri + "a/b"), bad_uri + "member/a/b"),
        "role": (ca.sign("role", "URI:snc://lab/witness/a"), bad_uri + "witness/a"),
    }
    names = "--cluster-name must be 1-63 of a-z, 0-9, -"
    clusters = [("lab2", "DIR/cert.pem: names cluster lab, not --cluster-name lab2"), ("Lab", names), ("a.b", names),
                ("c" * 63, f"DIR/cert.pem: names cluster lab, not --cluster-name {'c' * 63}"), ("c" * 64, names)]
    port = lx.free_ports(1)[0]
    server = [pa.SERVER, "--shards", 1, "--leases", "nl@127.0.0.1:1", "--lease-authority", 1, "--data-dir", "/proc/none"]

    def start(program, name, cluster, why):
        d = dirs[name][0]
        own = long if name == "long" else "node-a"
        args = server if program == "snc_server" else [
            pa.WITNESS, "--port", port, "--state", "/proc/none", "--new-state", 1, "--peers", f"{own}@127.0.0.1:{port}"]
        rc, out = lx.run_exit(args + ["--tls-dir", d, "--cluster-name", cluster])
        out = out.replace(d, "DIR")
        if isinstance(why, tuple):  # by library
            why = why["snc_rs_" in os.path.realpath(args[0])]
        if why is None:
            assert rc not in (0, 2) and "DIR/" not in out, (program, name, rc, out)
        else:
            said = f"{program}: {'--tls-dir DIR' if program == 'snc_server' else 'TLS'}: {why}\n"
            assert rc == 2 and out.endswith(said), (program, name, cluster, rc, out)

    all = [(name, "lab", why) for name, (_, why) in dirs.items()] + [("good", c, why) for c, why in clusters]
    with ThreadPoolExecutor(4) as pool:
        list(pool.map(lambda a: start(*a), [(p, *s) for p in ("snc_server", "snc_witness") for s in all]))


def case_elsewhere(work):
    """A server on loopback does not start with a peer on another machine that has to reach it."""
    d, away = pa.CA(work).issue("member", "node-a"), "192.0.2.1"
    pair = ["--replica-of", "node-b@127.0.0.1:9", "--admin-endpoint", "127.0.0.1:7", "--admin-port", 7]
    for witness, args, why in [
            (away, pair + ["--witness", f"w@{away}:3"], f"--witness {away} polls this node's admin port"),
            ("127.0.0.1", ["--accept-acked-write-loss", "--replica-of", f"node-b@{away}:9", "--seed-port", 8],
             f"--replica-of {away} fetches seeds from --seed-port"),
            ("127.0.0.1", ["--standby", 9, "--seed-from", f"node-b@{away}:9"],
             f"--seed-from {away} is the primary, which dials this standby"),
            ("127.0.0.1", pair + ["--witness", "w@127.0.0.1:3", "--rejoin", f"5,node-b@{away}:9,node-b@{away}:8"],
             f"--rejoin {away} dials this node")]:
        rc, out = lx.run_exit([pa.SERVER, "--shards", 1, "--data-dir", "/proc/none", "--leases", f"w@{witness}:3",
                               "--lease-authority", 1, "--tls-dir", d, "--cluster-name", "lab"] + args)
        assert rc == 2 and out.endswith(
            f"snc_server: {why} on another machine, but every listener binds 127.0.0.1: it could not reach this node. Pass "
            "--host with this machine's address (or --host 0.0.0.0) and --tls-dir (docs/LISTENER_EXPOSURE.md)\n"), (rc, out)
        said = "replicating without witnesses: a failover can lose acknowledged writes (--accept-acked-write-loss)\n"
        assert (said in out) == ("--accept-acked-write-loss" in args), out


def case_flags(work):
    """What a server and a witness refuse about their hosts, names and peers, word for word."""
    d, at = pa.CA(work).issue("member", "node-a"), "127.0.0.1"
    tls, plain = ["--tls-dir", d, "--cluster-name", "lab"], ["--leases", f"{at}:3", "--lease-authority", 1]
    named = ["--leases", f"w@{at}:3", "--lease-authority", 1, *tls]
    server = [pa.SERVER, "--shards", 1, "--data-dir", "/proc/none"]
    witness = [pa.WITNESS, "--port", 7, "--state", "/proc/none", "--new-state", 1]
    together = "--tls-dir and --cluster-name go together"
    names = "in TLS mode --replica-of, --seed-from and both --rejoin peers are NAME@HOST:PORT"
    for args, why in [
            (server + plain + tls[:2], together), (server + plain + tls[2:], together),
            (server + plain + ["--standby", 9, "--standby-host", "localhost"], "--standby-host localhost is not an IPv4 address"),
            *((server + plain + ["--standby", 9, flag, "0.0.0.0"],
               "binding 0.0.0.0 needs --tls-dir: without it every listener is loopback only "
               "(docs/PORT_AUTHENTICATION_DESIGN.md 5.1)") for flag in ("--host", "--standby-host")),
            (server + plain + ["--replica-of", f"{at}:9"],
             "--replica-of without --witness can lose acknowledged writes on failover (AFR-R-10, R-11); add --witness, "
             "--replica-timeout-ms 0 (sync: never continue alone), or --accept-acked-write-loss"),
            (server + named + ["--replica-of", f"{at}:9", "--replica-timeout-ms", 0], names),
            (server + named + ["--standby", 9, "--seed-from", f"{at}:9"], names),
            *((server + named + ["--replica-of", f"node-b@{at}:5", "--replica-timeout-ms", 0, "--rejoin", f"5,{a}{at}:9,{s}{at}:8"],
               names) for a, s in (("", "node-b@"), ("node-b@", ""))),
            (server + named + ["--replica-of", f"node-b@{at}:5", "--replica-timeout-ms", 0, "--rejoin",
                               f"5,node-b@{at}:9,node-c@{at}:9"], f"--rejoin: {at}:9 is configured as both node-b and node-c"),
            (server + named + ["--cluster", f"node-a@{at}:5:1,{at}:6:1", "--group", 0, "--member", 0],
             "in TLS mode every --cluster member is NAME@HOST:..."),
            (witness + tls[:2], together), (witness + tls[2:], together),
            (witness + tls + ["--peers", f"node-a@{at}:7,{at}:8"],
             f"in TLS mode every --peers entry is NAME@HOST:PORT ({at}:8 has no name)"),
            (witness + tls + ["--peers", f"node-b@{at}:7"],
             "--peers names this witness (--id 0) node-b, but its certificate is node-a")]:
        rc, out = lx.run_exit(args)
        assert rc == 2 and out.endswith(f"snc_{'witness' if args[0] == pa.WITNESS else 'server'}: {why}\n"), (args[3:], rc, out)


class Fake(pa.FakeServer):
    """A standby's port that notes what its caller offers."""

    def __init__(self, port, d, alpn="snc-repl/3", ca=None):
        super().__init__(port, d, alpn or "x")
        self.asked = []
        self.ctx.sni_callback = lambda _, name, __: self.asked.append(name)


def case_dialed(work):
    """A primary shows who it is to nobody but the member it named, and never that name in clear."""
    pr, ca, other = lx.Procs(work), pa.CA(work), pa.CA(work, sub="other")
    try:
        w, *ports = lx.free_ports(4)
        peers = pa.witnesses(pr, work, ca, ["w1"], [w])
        auth, me = pa.authority(peers, ca.issue("operator", "op")), ca.issue("member", "node-a")
        real, fake = ca.issue("member", "node-b"), other.issue("member", "node-b")
        shutil.copy(f"{ca.dir}/ca.pem", f"{fake}/ca.pem")  # it takes this primary's certificate
        fakes = {"real": Fake(ports[0], real), "another CA": Fake(ports[1], fake), "no protocol": Fake(ports[2], real)}
        fakes["no protocol"].ctx.set_alpn_protocols([])
        why = {"no protocol": "the server did not select snc-repl/3", "another CA": "invalid peer certificate: BadSignature"
               if pa.RUST else "unable to get local issuer certificate"}
        for i, (what, f) in enumerate(fakes.items()):
            pr.start(what, [pa.SERVER, "--shards", 1, "--objects", 1000, "--data-dir", f"{work}/p{i}",
                            "--accept-acked-write-loss", "--replica-of", f"node-b@127.0.0.1:{ports[i]}", "--leases", peers,
                            "--lease-authority", auth] + pa.tls_args(me))
        lx.wait(lambda: fakes["real"].got, "its Hello to the real one")
        time.sleep(1)
        for what, f in fakes.items():
            assert set(f.asked) == {None}, (what, f.asked)
            if what != "real":
                assert not f.got and f"snc: replication: TLS refused 127.0.0.1: {why[what]}\n" in pr.log(what), pr.log(what)
        assert "refused" not in pr.log("real"), pr.log("real")
    finally:
        [f.close() for f in fakes.values()]
        pr.stop()


def case_accepted(work):
    """What a caller sees that is refused, and that no session is kept for one that is not."""
    pr, ca = lx.Procs(work), pa.CA(work)
    try:
        w, = lx.free_ports(1)
        pa.witnesses(pr, work, ca, ["w1"], [w])
        op, app = ca.issue("operator", "op"), ca.issue("client", "app")

        def asks(d, alpn, change=lambda c: None):
            ctx = pa.client_ctx(d, alpn)
            change(ctx)
            with socket.create_connection(("127.0.0.1", w), 5) as raw:
                try:
                    s = ctx.wrap_socket(raw)
                    s.sendall(b"PLACEMENT GET\n")
                    got = s.recv(100)
                    return got, s.session.has_ticket, s.selected_alpn_protocol()
                except OSError as e:
                    # An alert, also one that this machine's OpenSSL has no name for.
                    return "ALERT" if type(e) is ssl.SSLError else repr(e)

        def sends(data):
            with socket.create_connection(("127.0.0.1", w), 5) as s:
                s.sendall(data)
                try:
                    return s.recv(100)
                except ConnectionResetError:
                    return b""

        def old(c):
            c.minimum_version, c.maximum_version = ssl.TLSVersion.TLSv1_2, ssl.TLSVersion.TLSv1_2

        two = lambda c: c.set_alpn_protocols(["a", "snc-witness/1"])
        for change in (lambda c: None, two):
            got = asks(op, "snc-witness/1", change)
            assert got == (b"NONE\n", False, "snc-witness/1"), got
        # Which alert it is, or that there is none, is the library's.
        for d, alpn, change in [(op, None, lambda c: None), (op, "snc-repl/3", lambda c: None),
                                (None, "snc-witness/1", lambda c: None), (app, "snc-witness/1", lambda c: None),
                                (op, "snc-witness/1", old)]:
            # What the caller sent meanwhile may cost it the alert.
            lx.wait(lambda: asks(d, alpn, change) == "ALERT", f"an alert for {d} {alpn}")
        hello = lambda n, more: b"\x16\x03\x01" + struct.pack(">H", n) + more
        for data in (hello(5, b"\1\0\0\1\0"), hello(2**16 - 1, bytes(99)), hello(0, b""), b"\x15\3\1\0\2\2\x28",
                     b"\x17\3\3\0\5hello"):
            got = sends(data)
            assert got[:1] in (b"", b"\x15"), (data, got)
        assert sends(b"GET / HTTP/1.0\r\n\r\n") == b""
        silent = [socket.create_connection(("127.0.0.1", w), 5) for _ in range(6)]
        said = "snc: witness: TLS refused 127.0.0.1: "
        lx.wait(lambda: said + "handshake pool full, evicted\n" in pr.log("w1"), "the line on an eviction")
        assert pr.log("w1").count(said) == 2, pr.log("w1")  # one of each kind a minute
        [c.close() for c in silent]
    finally:
        pr.stop()


def case_kept(work):
    """No connection is kept for a caller with a certificate in its chain that expires within 30 days."""
    pr, ca = lx.Procs(work), pa.CA(work)
    try:
        w, = lx.free_ports(1)
        soon, late = pa.stamp(time.time() + 29.5 * 86400), pa.stamp(time.time() + 31 * 86400)
        ca.sign("w1", "URI:snc://lab/member/w1", None, soon)
        pa.witnesses(pr, work, ca, ["w1"], [w])
        lx.wait(lambda: "snc: TLS: this process's certificate expires in 29 days\n" in pr.log("w1"), "the line on it")

        def through(name, until):
            """A certificate for a year, issued by one that is valid until then."""
            d, run = os.path.join(work, name), lambda *a: pa.sh(pa.OPENSSL, *a)
            os.makedirs(d)
            key = ("-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes")
            with open(f"{d}/ext", "w") as f:
                f.write("basicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign\n")
            run("req", "-new", *key, "-subj", f"/CN=mid {name}", "-keyout", f"{d}/ca.key", "-out", f"{d}/req.pem")
            run("x509", "-req", "-in", f"{d}/req.pem", "-CA", f"{ca.dir}/ca.pem", "-CAkey", f"{ca.dir}/ca.key",
                "-CAcreateserial", "-sha256", "-extfile", f"{d}/ext", "-out", f"{d}/ca.pem", "-not_after", until)
            mid = pa.CA.__new__(pa.CA)
            mid.dir, mid.cluster = d, ca.cluster
            leaf = mid.sign("node-z", "URI:snc://lab/member/node-z")
            with open(f"{leaf}/cert.pem", "a") as f:
                f.write(open(f"{d}/ca.pem").read())
            return leaf

        for name, d, answer in [("a", ca.sign("a", "URI:snc://lab/member/a", None, soon), "NO keep full"),
                                ("b", ca.sign("b", "URI:snc://lab/member/b", None, late), "OK keep"),
                                ("c", through("c", soon), "NO keep full"), ("d", through("d", late), "OK keep")]:
            got = pa.tls_ask(w, "PLACEMENT GET", d), pa.tls_ask(w, "KEEP 1", d)
            assert got == ("NONE", answer), (name, got)
    finally:
        pr.stop()


def main():
    for name in sys.argv[2:] or [k[5:] for k in globals() if k.startswith("case_")]:
        case, work = globals()[f"case_{name}"], tempfile.mkdtemp(prefix="snc-tls-")
        try:
            case(work)
            print(f"{name}: {case.__doc__.splitlines()[0]}", flush=True)
        finally:
            shutil.rmtree(work)


if __name__ == "__main__":
    main()
