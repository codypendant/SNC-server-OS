"""Port authentication, slice S1 (docs/PORT_AUTHENTICATION_DESIGN.md 5.7, 13):
mutual TLS on the replication, seed, node link and witness channels.

  A1 profile    three TLS witnesses, snc_ctl lease-authority, a TLS primary and
                standby with no --port and no --admin-port: the link is live
                from the verified name, leases are taken, only the replication,
                seed and witness ports listen, and all stop cleanly
  A2 witness    a plain TCP client, a self-signed certificate, another CA,
                another cluster, an expired certificate, two URI names, no
                ALPN, a wrong ALPN and a client certificate get no SNC byte;
                an operator gets PLACEMENT GET and HEALTH cert_days, but its
                PREPARE, ACCEPT and COMMIT are closed unanswered
  A3 dialer     a primary dialing a "standby" that shows an operator, client,
                other-cluster or wrongly named certificate sends it nothing
  A4 names      a witness entry answered by a valid member with another name
                gives no Paxos credit: no majority, no lease block
  A5 starts     start refusals: plaintext off loopback, key mode, expired own
                certificate, --port in TLS mode, missing or repeated names
                (admin peers included), --tls-dir without --cluster-name
  A6 links      node links between two TLS cluster members come up; a member
                whose certificate does not carry its map name is not linked to
  A7 expiry     a link made before the primary's certificate expires stays up
                after it; a new one is refused; cert_days 0 logs the warning
  A8 strays     the primary relinks under strays at the standby: direct,
                with 8 silent sources and one sending bytes on 4 connections;
                through a proxy that passes a whole ClientHello at once and
                the TLS second flight 200 ms later, or (plain) the Hello's
                first byte at once and the rest later, under 4 or 8 silent
                sources, with and without the byte source. The delayed runs
                without the byte source fail under the old rule (oldest of
                the busiest address). Recorded as limits, not required: a
                partial ClientHello and a withheld Hello or ClientHello (5.4)
  A9 ports      every port that takes orders (replication, seed, node link,
                witness, admin) refuses a good one from another cluster, CA
                or role, and keeps its state; a member's is carried out

Needs tools/snc_certs.sh and an OpenSSL 3.4+ command line for exact validity
dates (OPENSSL35, default /opt/openssl-3.5.10/bin/openssl)."""
import datetime
import os
import re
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

BUILD = lx.BUILD
SERVER, WITNESS, CTL = lx.SERVER, lx.WITNESS, os.path.join(BUILD, "snc_ctl")
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CERTS = os.path.join(ROOT, "tools", "snc_certs.sh")
OPENSSL = os.environ.get("OPENSSL35", "/opt/openssl-3.5.10/bin/openssl")
RS = os.path.join(ROOT, "rust", "target", "release", "snc_rs_server")
RUST = os.path.basename(os.path.realpath(SERVER)) == "snc_rs_server"
LIBRARY = "rustls 0.23" if RUST else "OpenSSL 3.5"


def sh(*args):
    subprocess.run([str(a) for a in args], check=True, capture_output=True)


class CA:
    def __init__(self, work, cluster="lab", sub="ca"):
        self.dir = os.path.join(work, sub)
        self.cluster = cluster
        sh(CERTS, "ca", self.dir, cluster)

    def issue(self, role, name, days=365):
        sh(CERTS, "issue", self.dir, role, name, "--days", days)
        return os.path.join(self.dir, name)

    def sign(self, name, san, not_before=None, not_after=None, out=None):
        """A leaf with any SAN and exact validity (OpenSSL 3.4+)."""
        out = out or os.path.join(self.dir, name)
        os.makedirs(out, exist_ok=True)
        sh("openssl", "req", "-new", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes",
           "-subj", f"/CN={name}", "-keyout", f"{out}/key.pem", "-out", f"{out}/req.pem")
        with open(f"{out}/ext", "w") as f:
            f.write(f"basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\n"
                    f"extendedKeyUsage=serverAuth,clientAuth\nsubjectAltName={san}\n")
        when = []
        if not_before:
            when += ["-not_before", not_before]
        when += ["-not_after", not_after] if not_after else ["-days", "365"]
        sh(OPENSSL, "x509", "-req", "-in", f"{out}/req.pem", "-CA", f"{self.dir}/ca.pem", "-CAkey",
           f"{self.dir}/ca.key", "-CAcreateserial", "-sha256", "-extfile", f"{out}/ext", "-out",
           f"{out}/cert.pem", *when)
        os.chmod(f"{out}/key.pem", 0o600)
        shutil.copy(f"{self.dir}/ca.pem", f"{out}/ca.pem")
        return out


def stamp(t):
    return datetime.datetime.fromtimestamp(t, datetime.timezone.utc).strftime("%Y%m%d%H%M%SZ")


def client_ctx(d, alpn):
    c = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    c.minimum_version = ssl.TLSVersion.TLSv1_3
    c.check_hostname = False
    c.verify_mode = ssl.CERT_NONE
    if d:
        c.load_cert_chain(f"{d}/cert.pem", f"{d}/key.pem")
    if alpn:
        c.set_alpn_protocols([alpn])
    return c


def tls_ask(port, line, d, alpn="snc-witness/1", timeout=5.0, src=None):
    """The reply line, or None when nothing came back (refused or closed)."""
    raw = socket.create_connection(("127.0.0.1", port), timeout=timeout, source_address=src and (src, 0))
    try:
        s = client_ctx(d, alpn).wrap_socket(raw)
        s.sendall((line + "\n").encode())
        buf = b""
        while not buf.endswith(b"\n"):
            b = s.recv(65536)
            if not b:
                break
            buf += b
        return buf.decode().strip() or None
    except (ssl.SSLError, OSError):
        return None
    finally:
        raw.close()


def plain_ask(port, line):
    s = socket.create_connection(("127.0.0.1", port), timeout=5)
    try:
        s.sendall((line + "\n").encode())
        return s.recv(65536)
    except OSError:
        return b""
    finally:
        s.close()


def tls_args(d, cluster="lab"):
    return ["--tls-dir", d, "--cluster-name", cluster]


def witnesses(pr, work, ca, names, ports, run=None):
    """TLS witnesses; run says which to start (default all)."""
    peers = ",".join(f"{n}@127.0.0.1:{p}" for n, p in zip(names, ports))
    for i, (n, p) in enumerate(zip(names, ports)):
        if run is not None and i not in run:
            continue
        pr.start(n, [WITNESS, "--port", p, "--state", f"{work}/{n}.state", "--new-state", 1, "--id", i,
                     "--peers", peers] + tls_args(ca.issue("member", n) if not os.path.exists(f"{ca.dir}/{n}")
                                                  else f"{ca.dir}/{n}"))
    for i, p in enumerate(ports):
        if run is None or i in run:
            lx.wait(lambda p=p: p in lx.listening(), f"witness {p}")
    return peers


def authority(peers, op):
    end = time.time() + 30
    while time.time() < end:
        r = subprocess.run([CTL, "--control", peers, *tls_args(op), "lease-authority"], capture_output=True,
                           text=True)
        if r.returncode == 0:
            return r.stdout.strip()
        time.sleep(0.2)
    raise AssertionError(f"no lease authority: {r.stderr}")


def pair(pr, work, ca, peers, auth, repl, seed, primary_dir=None, prefix=""):
    pd = primary_dir or ca.issue("member", "node-a")
    sd = f"{ca.dir}/node-b" if os.path.exists(f"{ca.dir}/node-b") else ca.issue("member", "node-b")
    pr.start(prefix + "primary", [SERVER, "--shards", 1, "--objects", 1000, "--data-dir", f"{work}/{prefix}p",
                                  "--accept-acked-write-loss", "--replica-of", f"node-b@127.0.0.1:{repl}", "--seed-port", seed, "--leases", peers,
                                  "--lease-authority", auth] + tls_args(pd))
    lx.wait(lambda: seed in lx.listening(), "seed port")
    pr.start(prefix + "standby", [SERVER, "--shards", 1, "--objects", 1000, "--data-dir", f"{work}/{prefix}s",
                                  "--standby", repl, "--seed-from", f"node-a@127.0.0.1:{seed}", "--leases", peers,
                                  "--lease-authority", auth] + tls_args(sd))


def owned_listeners(pid):
    """Ports the process listens on (its socket inodes in /proc/net/tcp)."""
    inodes = set()
    for fd in os.listdir(f"/proc/{pid}/fd"):
        try:
            t = os.readlink(f"/proc/{pid}/fd/{fd}")
        except OSError:
            continue
        if t.startswith("socket:["):
            inodes.add(t[8:-1])
    ports = set()
    for table in [t for t in ("/proc/net/tcp", "/proc/net/tcp6") if os.path.exists(t)]:
        with open(table) as f:
            next(f)
            for line in f:
                p = line.split()
                if p[3] == "0A" and p[9] in inodes:
                    ports.add(int(p[1].split(":")[1], 16))
    return ports


def a1_profile(work):
    pr = lx.Procs(work)
    ca = CA(work)
    try:
        wp = lx.free_ports(3)
        peers = witnesses(pr, work, ca, ["w1", "w2", "w3"], wp)
        auth = authority(peers, ca.issue("operator", "op"))
        repl, seed = lx.free_ports(2, span=10)
        pair(pr, work, ca, peers, auth, repl, seed)
        lx.wait(lambda: "replication link from node-a" in pr.log("standby"), "standby linked from node-a")
        lx.wait(lambda: "lease authority verified" in pr.log("primary"), "primary lease block")
        nodes = [p for p in pr.ps if p.args[0] == SERVER]
        ports = set().union(*(owned_listeners(p.pid) for p in nodes))
        assert ports == {repl, seed}, f"only replication and seed may listen, got {sorted(ports)}"
        lx.wait(lambda: "ports none" in pr.log("primary") and "ports none" in pr.log("standby"), "client ports none")
        for name in ("primary", "standby"):
            assert "as node-" in pr.log(name) and LIBRARY in pr.log(name), pr.log(name)
        for p in nodes:
            p.send_signal(signal.SIGTERM)
        for p in nodes:
            assert p.wait(timeout=20) == 0, (p.args, p.returncode)
        print("  A1: S1 profile up, link from node-a, lease taken, only replication+seed+witness ports, clean stop")
    finally:
        pr.stop()


def a2_witness(work):
    pr = lx.Procs(work)
    ca = CA(work)
    try:
        (w,) = lx.free_ports(1)
        witnesses(pr, work, ca, ["w1"], [w])
        op = ca.issue("operator", "op")
        r = tls_ask(w, "PLACEMENT GET", op)
        assert r is not None and r.split()[0] in ("NONE", "MAP"), r
        r = tls_ask(w, "HEALTH", op)
        assert r and r.startswith("OK cert_days=36"), r
        member = f"{ca.dir}/w1"
        assert tls_ask(w, "PLACEMENT GET", member) is not None
        other = CA(work, sub="other")
        other_cluster = CA(work, cluster="lab2", sub="lab2")
        shutil.copy(f"{ca.dir}/ca.key", f"{other_cluster.dir}/ca.key")
        shutil.copy(f"{ca.dir}/ca.pem", f"{other_cluster.dir}/ca.pem")
        now = time.time()
        bad = {
            "self-signed": None,
            "other CA": other.issue("operator", "op"),
            "other cluster": other_cluster.issue("operator", "op"),
            "expired": ca.sign("old", "URI:snc://lab/operator/old", stamp(now - 7200), stamp(now - 3600)),
            "two URIs": ca.sign("two", "URI:snc://lab/operator/a,URI:snc://lab/operator/b"),
            "client role": ca.issue("client", "app"),
            "bad URI": ca.sign("bad", "URI:https://lab/operator/x"),
        }
        ss = os.path.join(work, "self")
        os.makedirs(ss)
        sh("openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes", "-subj",
           "/CN=self", "-addext", "subjectAltName=URI:snc://lab/operator/self", "-keyout", f"{ss}/key.pem",
           "-out", f"{ss}/cert.pem", "-days", "30")
        bad["self-signed"] = ss
        for what, d in bad.items():
            assert tls_ask(w, "PLACEMENT GET", d) is None, f"{what} was answered"
        assert tls_ask(w, "PLACEMENT GET", None) is None, "no client certificate was answered"
        assert tls_ask(w, "PLACEMENT GET", op, alpn=None) is None, "no ALPN was answered"
        assert tls_ask(w, "PLACEMENT GET", op, alpn="snc-repl/3") is None, "wrong ALPN was answered"
        assert plain_ask(w, "PLACEMENT GET") == b"", "plain TCP got bytes"
        # Acceptor verbs, in every spelling the witness's parser accepts (Duet F1 on #332).
        forged = []
        for msg in ("PREPARE placement 5 99 4 -", "ACCEPT placement 5 99 5 forged", "COMMIT placement 5 forged"):
            verb, rest = msg.split(" ", 1)
            forged += [msg, f"\t{msg}", f" {msg}", f"  {msg}", f"{verb}\t{rest}", f" \t{verb}  {rest}"]
        before = tls_ask(w, "READ placement", member)
        assert before and before.startswith("STATE"), before
        state = open(f"{work}/w1.state", "rb").read()
        for line in forged:
            assert tls_ask(w, line, op) is None, f"operator {line!r} was answered"
        assert open(f"{work}/w1.state", "rb").read() == state, "an operator acceptor message changed state"
        assert tls_ask(w, "READ placement", member) == before
        # And after a reopen of the state file.
        wp = next(p for p in pr.ps if p.args[0] == WITNESS)
        wp.kill()
        wp.wait()
        args = list(wp.args)
        i = args.index("--new-state")
        del args[i:i + 2]
        lx.wait(lambda: w not in lx.listening(), "witness down")
        pr.start("w1b", args)
        lx.wait(lambda: w in lx.listening(), "witness back")
        assert tls_ask(w, "READ placement", member) == before, "the chosen value changed across a reopen"
        assert tls_ask(w, "PLACEMENT GET", op) is not None
        # Control: the same spellings from a member reach the acceptor, so the test would see them.
        assert tls_ask(w, "\tCOMMIT placement 5 forged", member) == "OK"
        assert tls_ask(w, "READ placement", member) == "STATE 5 forged", "member control did not reach the acceptor"
        print(f"  A2: {len(bad) + 4} refusals; {len(forged)} operator acceptor spellings closed, state unchanged across "
              "a reopen; member control reaches the acceptor; PLACEMENT GET and HEALTH answered")
    finally:
        pr.stop()


class FakeServer:
    """Accepts TLS on port with the given certificate; records app bytes."""

    def __init__(self, port, d, alpn):
        self.got = b""
        self.handshakes = 0
        self.stop = False
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.minimum_version = ssl.TLSVersion.TLSv1_3
        ctx.load_cert_chain(f"{d}/cert.pem", f"{d}/key.pem")
        ctx.load_verify_locations(f"{d}/ca.pem")
        ctx.verify_mode = ssl.CERT_REQUIRED
        ctx.set_alpn_protocols([alpn])
        self.ls = socket.socket()
        self.ls.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.ls.bind(("127.0.0.1", port))
        self.ls.listen(16)
        self.ls.settimeout(0.2)
        self.ctx = ctx
        self.t = threading.Thread(target=self.run, daemon=True)
        self.t.start()

    def run(self):
        while not self.stop:
            try:
                c, _ = self.ls.accept()
            except OSError:
                continue
            c.settimeout(1.0)
            try:
                s = self.ctx.wrap_socket(c, server_side=True)
                self.handshakes += 1
                while True:
                    b = s.recv(4096)
                    if not b:
                        break
                    self.got += b
            except (ssl.SSLError, OSError):
                pass
            finally:
                c.close()

    def close(self):
        self.stop = True
        self.t.join()
        self.ls.close()


def a3_dialer(work):
    ca = CA(work)
    other_cluster = CA(work, cluster="lab2", sub="lab2")
    shutil.copy(f"{ca.dir}/ca.key", f"{other_cluster.dir}/ca.key")
    shutil.copy(f"{ca.dir}/ca.pem", f"{other_cluster.dir}/ca.pem")
    cases = [("operator", ca.issue("operator", "node-b")),
             ("client", ca.issue("client", "app")),
             ("other cluster", other_cluster.issue("member", "node-b")),
             ("wrong name", ca.issue("member", "node-c"))]
    # The control: a real node-b, issued from a copy of the CA (node-b is taken above as an operator).
    real = CA(work, sub="real")
    shutil.copy(f"{ca.dir}/ca.key", f"{real.dir}/ca.key")
    shutil.copy(f"{ca.dir}/ca.pem", f"{real.dir}/ca.pem")
    cases.append(("control: node-b", real.issue("member", "node-b")))
    for what, d in cases:
        pr = lx.Procs(work)
        try:
            w, repl = lx.free_ports(2)
            peers = witnesses(pr, work, ca, ["w1"], [w])
            auth = authority(peers, f"{ca.dir}/op" if os.path.exists(f"{ca.dir}/op") else ca.issue("operator", "op"))
            fake = FakeServer(repl, d, "snc-repl/3")
            shutil.rmtree(f"{work}/p", ignore_errors=True)
            pr.start("primary", [SERVER, "--shards", 1, "--objects", 1000, "--data-dir", f"{work}/p",
                                 "--accept-acked-write-loss", "--replica-of", f"node-b@127.0.0.1:{repl}", "--leases", peers,
                                 "--lease-authority", auth] + tls_args(f"{ca.dir}/node-a" if os.path.exists(
                                     f"{ca.dir}/node-a") else ca.issue("member", "node-a")))
            time.sleep(3)
            fake.close()
            if what.startswith("control"):
                assert fake.got, "the control standby got no bytes: the test proves nothing"
            else:
                assert fake.got == b"", f"{what}: the primary sent {len(fake.got)} bytes"
                assert "TLS refused" in pr.log("primary"), pr.log("primary")
        finally:
            pr.stop()
            for n in ("w1",):
                try:
                    os.remove(f"{work}/{n}.state")
                except FileNotFoundError:
                    pass
    print(f"  A3: the primary sent nothing to {len(cases) - 1} wrong standbys; the control got its Hello")


def a4_names(work):
    for impostor in (True, False):
        pr = lx.Procs(work)
        ca = CA(work, sub=f"ca{int(impostor)}")
        try:
            ports = lx.free_ports(3)
            peers = ",".join(f"{n}@127.0.0.1:{p}" for n, p in zip(("w1", "w2", "w3"), ports))
            pr.start("w1", [WITNESS, "--port", ports[0], "--state", f"{work}/a4w1.{impostor}", "--new-state", 1,
                            "--id", 0, "--peers", peers] + tls_args(ca.issue("member", "w1")))
            if impostor:
                # A genuine member, but not the one the w2 entry names.
                ipeers = ",".join(f"{n}@127.0.0.1:{p}" for n, p in zip(("w1", "w4", "w3"), ports))
                pr.start("w4", [WITNESS, "--port", ports[1], "--state", f"{work}/a4w4", "--new-state", 1, "--id", 1,
                                "--peers", ipeers] + tls_args(ca.issue("member", "w4")))
            else:
                pr.start("w2", [WITNESS, "--port", ports[1], "--state", f"{work}/a4w2", "--new-state", 1, "--id", 1,
                                "--peers", peers] + tls_args(ca.issue("member", "w2")))
            for p in ports[:2]:
                lx.wait(lambda p=p: p in lx.listening(), f"witness {p}")
            r = tls_ask(ports[0], "LEASES TAKE 1", ca.issue("operator", "op"), timeout=30)
            if impostor:
                assert not (r or "").startswith("BLOCK"), f"a majority was counted with an impostor: {r}"
            else:
                assert (r or "").startswith("BLOCK"), f"the control quorum failed: {r}"
        finally:
            pr.stop()
    print("  A4: a wrongly named member gives no credit (no block); the named pair takes one")


def a5_starts(work):
    ca = CA(work)
    n = ca.issue("member", "node-a")
    w = lx.free_ports(1)[0]
    base = [SERVER, "--shards", 1, "--objects", 1000]
    loose = os.path.join(work, "loose")
    shutil.copytree(n, loose)
    os.chmod(f"{loose}/key.pem", 0o644)
    now = time.time()
    old = ca.sign("old", "URI:snc://lab/member/old", stamp(now - 7200), stamp(now - 3600))
    named = f"n1@127.0.0.1:{w}"
    cases = [
        ("plaintext --host 0.0.0.0", base + ["--host", "0.0.0.0"], "needs --tls-dir"),
        ("plaintext --host on a LAN address", base + ["--host", "192.0.2.1"], "needs --tls-dir"),
        ("witness plaintext off loopback", [WITNESS, "--port", w, "--state", f"{work}/x", "--new-state", 1,
                                            "--host", "0.0.0.0"], "loopback"),
        ("--tls-dir alone", base + ["--tls-dir", n], "go together"),
        ("key readable by others", base + tls_args(loose), "key"),
        ("expired own certificate", base + tls_args(old), "expired"),
        ("another cluster's certificate", base + tls_args(n, "lab2"), "lab2"),
        ("unnamed --rejoin", base + ["--rejoin", "7002,127.0.0.1:7003,node-b@127.0.0.1:7004"] + tls_args(n),
         "NAME@"),
        ("unnamed --leases", base + ["--leases", f"127.0.0.1:{w}"] + tls_args(n), "NAME@"),
        ("repeated name", base + ["--leases", f"{named},n1@127.0.0.1:{w + 1}"] + tls_args(n), "twice"),
        ("one address, two names", base + ["--leases", f"n1@127.0.0.1:{w},n2@127.0.0.1:{w}"] + tls_args(n),
         "configured as both"),
        ("one address, two names across lists", base + ["--witness", named, "--leases", f"n2@127.0.0.1:{w}"]
         + tls_args(n), "configured as both"),
        ("one name, two addresses across lists", base + ["--witness", named, "--leases", f"n1@127.0.0.1:{w + 1}"]
         + tls_args(n), "two addresses"),
        ("unnamed --replica-of", base + ["--replica-of", "127.0.0.1:7005"] + tls_args(n), "NAME@"),
        ("unnamed --cluster member", base + ["--cluster", "127.0.0.1:7006:1:7007", "--group", 0, "--member", 0]
         + tls_args(n), "NAME@"),
        ("witness watching an unnamed node",
         [WITNESS, "--port", w, "--state", f"{work}/y", "--new-state", 1, "--primary", "node-x@127.0.0.1:7008",
          "--standby", "127.0.0.1:7009", "--peers", f"node-a@127.0.0.1:{w}"] + tls_args(n), "NAME@"),
        ("witness --group with an unnamed node",
         [WITNESS, "--port", w, "--state", f"{work}/z", "--new-state", 1, "--group",
          "1=127.0.0.1:7010,node-y@127.0.0.1:7011", "--peers", f"node-a@127.0.0.1:{w}"] + tls_args(n), "NAME@"),
        ("watched node named as a witness",
         [WITNESS, "--port", w, "--state", f"{work}/v", "--new-state", 1, "--primary", f"node-a@127.0.0.1:{w}",
          "--standby", "node-y@127.0.0.1:7011", "--peers", f"node-a@127.0.0.1:{w}"] + tls_args(n),
         "configured as both"),
    ]
    for what, args, word in cases:
        if RUST and "--cluster" in args:
            continue  # it has no clusters yet
        if args[0] == SERVER:
            # A named lease authority, never dialed: each start is refused first.
            if not {"--leases", "--witness"} & set(args):
                args = args + ["--leases", "nl@127.0.0.1:1" if "--tls-dir" in args else "127.0.0.1:1"]
            args = args + ["--lease-authority", 1]
        rc, out = lx.run_exit(args)
        assert rc == 2, f"{what}: exit {rc}\n{out}"
        assert word in out, f"{what}: no '{word}' in\n{out}"
    # --rejoin is checked whole before anything touches the data directory.
    kept = os.path.join(work, "kept")
    os.makedirs(kept)
    open(f"{kept}/marker", "w").close()
    for seed in ("node-b@127.0.0.1:70x4", "node-b@127.0.0.1", "Bad!@127.0.0.1:7004", "node-b@no-such-host.invalid:7004"):
        rc, out = lx.run_exit(base + ["--data-dir", kept, "--rejoin", f"7002,node-b@127.0.0.1:7003,{seed}"]
                              + tls_args(n))
        assert rc == 2 and "--rejoin takes" in out, f"--rejoin seed {seed}: exit {rc}\n{out}"
        assert os.listdir(kept) == ["marker"], os.listdir(kept)
        assert not [d for d in os.listdir(work) if d.startswith("kept.stale")], os.listdir(work)
    if os.path.exists(RS):
        rc, out = lx.run_exit([RS, "--shards", 1, "--data-dir", f"{work}/rs", "--host", "0.0.0.0", "--leases", "127.0.0.1:1",
                               "--lease-authority", 1])
        assert rc == 2 and "needs --tls-dir" in out, out
    print(f"  A5: {len(cases)} start refusals, 4 malformed --rejoin seeds with the data directory untouched"
          f"{' + snc_rs_server' if os.path.exists(RS) else ''}")


def established(a, b):
    """True when a TCP connection joins ports a and b."""
    with open("/proc/net/tcp") as f:
        next(f)
        for line in f:
            p = line.split()
            if p[3] != "01":
                continue
            l, r = int(p[1].split(":")[1], 16), int(p[2].split(":")[1], 16)
            if {l, r} == {a, b} or (r in (a, b)):
                return True
    return False


def a6_links(work):
    for wrong in (False, True):
        pr = lx.Procs(work)
        ca = CA(work, sub=f"ca{int(wrong)}")
        try:
            (w,) = lx.free_ports(1)
            peers = witnesses(pr, work, ca, ["w1"], [w])
            auth = authority(peers, ca.issue("operator", "op"))
            l0, l1, c0, c1 = lx.free_ports(4, span=2)
            cluster = f"node-0@127.0.0.1:{l0}:1:{c0},node-1@127.0.0.1:{l1}:1:{c1}"
            certs = [ca.issue("member", "node-0"), ca.issue("member", "node-9" if wrong else "node-1")]
            for m in (0, 1):
                pr.start(f"m{m}", [SERVER, "--shards", 1, "--objects", 1000, "--cluster", cluster, "--group", m,
                                   "--member", 0, "--links-generation-file", f"{work}/gen{m}.{wrong}",
                                   "--leases", peers, "--lease-authority", auth] + tls_args(certs[m]))
            if not wrong:
                lx.wait(lambda: established(l0, l1) and established(l1, l0), "node links both ways")
            else:
                lx.wait(lambda: "node link" in pr.log("m0") and "TLS refused" in pr.log("m0"),
                        "member 0 refuses node-9 at node-1's address")
        finally:
            pr.stop()
            os.remove(f"{work}/w1.state")
    print("  A6: TLS node links up between named members; a wrongly named member refused by the dialer")


def a7_expiry(work):
    pr = lx.Procs(work)
    ca = CA(work)
    try:
        (w,) = lx.free_ports(1)
        peers = witnesses(pr, work, ca, ["w1"], [w])
        auth = authority(peers, ca.issue("operator", "op"))
        end = time.time() + 12
        short = ca.sign("node-a", "URI:snc://lab/member/node-a", None, stamp(end))
        repl, seed = lx.free_ports(2, span=10)
        pair(pr, work, ca, peers, auth, repl, seed, primary_dir=short)
        lx.wait(lambda: "replication link from node-a" in pr.log("standby"), "link before expiry")
        assert "expires in 0 days" in pr.log("primary"), pr.log("primary")
        time.sleep(max(0, end - time.time()) + 2)
        assert pr.log("standby").count("replication link from") == 1
        primary, standby = (p for p in pr.ps if p.args[0] == SERVER)
        assert primary.poll() is None, "primary stopped"
        # A new connection after expiry: restart the standby.
        standby.kill()
        standby.wait()
        pr.start("standby2", [SERVER, "--shards", 1, "--objects", 1000, "--data-dir", f"{work}/s",
                              "--standby", repl, "--leases", peers, "--lease-authority", auth]
                 + tls_args(f"{ca.dir}/node-b"))
        lx.wait(lambda: "TLS refused 127.0.0.1: " in pr.log("standby2"), "a refusal")
        time.sleep(1)
        assert "expired" in pr.log("standby2") and "replication link from" not in pr.log("standby2"), pr.log("standby2")
        print("  A7: link made before expiry outlives it; a new one after is refused; 0-day warning logged")
    finally:
        pr.stop()


def strays(stop, sources, port, byte):
    """Keeps a pending connection from each source address, re-made when closed."""
    socks = [None] * len(sources)
    while not stop.is_set():
        for i, src in enumerate(sources):
            s = socks[i]
            if s is not None:
                try:
                    if s.recv(1) == b"":
                        s.close()
                        socks[i] = None
                except BlockingIOError:
                    pass
                except OSError:
                    s.close()
                    socks[i] = None
                continue
            try:
                s = socket.socket()
                s.bind((src, 0))
                s.settimeout(0.5)
                s.connect(("127.0.0.1", port))
                if byte:
                    s.sendall(b"\x16")
                s.setblocking(False)
                socks[i] = s
            except OSError:
                pass
        time.sleep(0.01)
    for s in socks:
        if s:
            s.close()


def recv_exact(s, n):
    b = b""
    while len(b) < n:
        d = s.recv(n - len(b))
        if not d:
            raise OSError("closed")
        b += d
    return b


def delay_proxy(stop, port, dest, first, delay=0.2):
    """Forwards each connection to dest. The client's first bytes go at once (first: "byte" one byte,
    "flight" its whole first TLS record, "withhold" none), the rest after delay."""
    ls = socket.create_server(("127.0.0.1", port))
    ls.settimeout(0.1)

    def pipe(a, b, hold):
        try:
            if hold:
                if first == "byte":
                    b.sendall(recv_exact(a, 1))
                elif first == "flight":
                    h = recv_exact(a, 5)
                    b.sendall(h + recv_exact(a, int.from_bytes(h[3:5], "big")))
                time.sleep(delay)
            while (d := a.recv(65536)):
                b.sendall(d)
        except OSError:
            pass
        for x in (a, b):
            try:
                x.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

    while not stop.is_set():
        try:
            c, _ = ls.accept()
        except socket.timeout:
            continue
        try:
            u = socket.create_connection(("127.0.0.1", dest))
        except OSError:
            c.close()
            continue
        c.settimeout(None)
        threading.Thread(target=pipe, args=(c, u, True), daemon=True).start()
        threading.Thread(target=pipe, args=(u, c, False), daemon=True).start()
    ls.close()


def relink(work, tag, tls, first, n_silent, byte_src, timeout=30):
    """Restarts the primary under strays at the standby's replication port; True if it relinks."""
    pr = lx.Procs(work)
    ca = CA(work, sub=f"ca-{tag}")
    stop = threading.Event()
    try:
        w, repl, seed, pp, sp, px = lx.free_ports(6, span=12)
        if first:
            threading.Thread(target=delay_proxy, args=(stop, px, repl, first), daemon=True).start()
        if tls:
            peers = witnesses(pr, work, ca, ["w1"], [w])
            auth = authority(peers, ca.issue("operator", "op"))
            pa, sb = tls_args(ca.issue("member", "node-a")), tls_args(ca.issue("member", "node-b"))
            ref = lambda n, h: f"{n}@{h}"  # noqa: E731
        else:
            pr.start("w1", lx.witness_state.lease_authority(BUILD, w, f"{work}/w1.state"))
            peers = f"127.0.0.1:{w}"
            auth = lx.witness_state.authority_id(BUILD, w)
            pa, sb = ["--port", pp], ["--port", sp]
            ref = lambda n, h: h  # noqa: E731
        for d in ("sp", "ss"):
            shutil.rmtree(f"{work}/{d}", ignore_errors=True)
        primary = [SERVER, "--shards", 1, "--objects", 1000, "--data-dir", f"{work}/sp", "--accept-acked-write-loss", "--replica-of",
                   ref("node-b", f"127.0.0.1:{px if first else repl}"), "--seed-port", seed, "--leases", peers,
                   "--lease-authority", auth] + pa
        pr.start("primary", primary)
        lx.wait(lambda: seed in lx.listening(), "seed")
        pr.start("standby", [SERVER, "--shards", 1, "--objects", 1000, "--data-dir", f"{work}/ss",
                             "--standby", repl, "--seed-from", ref("node-a", f"127.0.0.1:{seed}"),
                             "--leases", peers, "--lease-authority", auth] + sb)
        lx.wait(lambda: "replication link from" in pr.log("standby"), "first link", timeout=timeout)
        ts = [threading.Thread(target=strays, args=(stop, [f"127.0.0.{10 + i}" for i in range(n_silent)], repl,
                                                    False), daemon=True)]
        if byte_src:
            ts.append(threading.Thread(target=strays, args=(stop, ["127.0.0.30"] * 4, repl, True), daemon=True))
        for t in ts:
            t.start()
        time.sleep(1.5)
        p = next(x for x in pr.ps if x.args == [str(a) for a in primary])
        p.send_signal(signal.SIGTERM)
        p.wait(timeout=20)
        pr.start("primary2", primary)
        try:
            lx.wait(lambda: pr.log("standby").count("replication link from") >= 2, "relink", timeout=timeout)
            return True
        except AssertionError:
            return False
    finally:
        stop.set()
        pr.stop()
        try:
            os.remove(f"{work}/w1.state")
        except FileNotFoundError:
            pass


def a8_strays(work):
    # (TLS, first bytes through the proxy or None for direct, silent sources, byte-sending source)
    must = [(False, None, 8, True), (True, None, 8, True),
            (True, "flight", 4, False), (True, "flight", 8, False), (True, "flight", 8, True),
            (False, "byte", 4, False), (False, "byte", 8, False), (False, "byte", 8, True)]
    for tls, first, n, byte in must:
        for rnd in range(2):
            what = f"{'TLS' if tls else 'plain'} {first or 'prompt'} {n} silent{' +bytes' if byte else ''}"
            assert relink(work, f"{int(tls)}{first}{n}{int(byte)}{rnd}", tls, first, n, byte), f"no relink: {what}"
            print(f"  A8: relinked, {what}, round {rnd}")
    for tls, first in ((True, "byte"), (False, "withhold"), (True, "withhold")):
        ok = relink(work, f"lim{int(tls)}{first}", tls, first, 8, False, timeout=10)
        print(f"  A8 limit (not required): {'TLS' if tls else 'plain'} {first}, 8 silent: "
              f"{'relinked' if ok else 'no relink in 10 s'}")


def a9_ports(work):
    """Each port that takes an order from another process gets one that it would carry out, from the wrong sender."""
    import test_standby_link as sl
    pr = lx.Procs(work)
    ca, other = CA(work), CA(work, sub="other")
    lab2 = CA(work, cluster="lab2", sub="lab2")
    for f in ("ca.key", "ca.pem"):
        shutil.copy(f"{ca.dir}/{f}", f"{lab2.dir}/{f}")
    member, op = ca.issue("member", "node-a"), ca.issue("operator", "op")
    bad = {"no certificate": None, "other CA": other.issue("member", "node-a"),
           "other cluster": lab2.issue("member", "node-a"), "client": ca.issue("client", "app")}
    try:
        w, repl, seed, admin, link, far, client = lx.free_ports(7)
        peers = witnesses(pr, work, ca, ["w1"], [w])
        auth = authority(peers, op)
        node_b = tls_args(ca.issue("member", "node-b"))
        d = f"{work}/s"
        pr.start("standby", [SERVER, "--shards", 1, "--objects", 1000, "--data-dir", d, "--standby", repl, "--seed-port",
                             seed, "--admin-port", admin, "--space-uuid", sl.UUID.hex(), "--leases", peers,
                             "--lease-authority", auth] + node_b)
        pr.start("linked", [SERVER, "--shards", 1, "--objects", 1000, "--port", client, "--group", 0, "--member", 0,
                            "--cluster", f"node-b@127.0.0.1:{link}:1,node-a@127.0.0.1:{far}:1", "--leases",
                            peers, "--lease-authority", auth, "--links-generation-file", f"{work}/gen"] + node_b)
        lx.wait(lambda: {seed, repl, admin, link} <= set(lx.listening()), "the ports")

        def says(port, alpn, d, message):
            with socket.create_connection(("127.0.0.1", port), 5) as raw:
                try:
                    with client_ctx(d, alpn).wrap_socket(raw) as s:
                        s.settimeout(5)
                        s.sendall(message)
                        return s.recv(4096)
                except OSError as e:
                    assert not isinstance(e, TimeoutError), (port, "was neither answered nor refused")
                    return b""

        peer = lambda crc: struct.pack("<4sHHIIQQQHBBI", b"SCN2", 1, 0, crc, 2, 1, 1, 5, 0, 1, 0, 1)
        assert says(link, "snc-link/1", member, peer(7)) == b""
        lx.wait(lambda: "ours " in pr.log("linked"), "the cluster's shape")
        shape = int(re.search(r"ours (\w+)", pr.log("linked"))[1], 16)
        hello = struct.pack("<8s16sHHIQ16sQ", sl.MAGIC, sl.UUID, 0, 1, sl.slot_crc(1), 0, sl.HISTORY, int(auth, 16)) + \
            sl.frame(kind=sl.PROVEN)
        orders = {"replication": (repl, "snc-repl/3", hello, sl.MAGIC),
                  "seed": (seed, "snc-seed/1", struct.pack("<8s16sQ", b"SNCSEED4", sl.UUID, int(auth, 16)),
                           b"SNCSEED4"),
                  "link": (link, "snc-link/1", peer(shape), b"SNCA"),
                  "witness": (w, "snc-witness/1", b"COMMIT placement 5 forged\n", b"OK"),
                  "admin": (admin, "snc-admin/1", b"PROMOTE\n", b"OK")}

        def state():
            files = {}
            for at, _, names in os.walk(d):
                files |= {f"{at}/{n}": open(f"{at}/{n}", "rb").read() for n in names}
            return files, open(f"{work}/w1.state", "rb").read(), says(admin, "snc-admin/1", op, b"STATUS\n"), \
                says(w, "snc-witness/1", op, b"READ placement\n")

        before = state()
        for name, (port, alpn, order, _) in orders.items():
            for who, cert in (bad | ({} if name == "admin" else {"operator": op})).items():
                assert says(port, alpn, cert, order) == b"", f"{name}: {who} was answered"
        assert state() == before
        for name, (port, alpn, order, answer) in orders.items():
            lx.wait(lambda: says(port, alpn, member, order).startswith(answer), f"the control: {name}")
        assert all(x != y for x, y in zip(state()[:2], before)), "the orders change nothing"
    finally:
        pr.stop()
    print(f"  A9: {len(orders)} ports take no order from another cluster, CA or role, and keep their state")


CASES = {"a1": a1_profile, "a2": a2_witness, "a3": a3_dialer, "a4": a4_names, "a5": a5_starts, "a6": a6_links,
         "a7": a7_expiry, "a8": a8_strays, "a9": a9_ports}


def main():
    pick = sys.argv[2:] or list(CASES)
    for name in pick:
        work = tempfile.mkdtemp(prefix=f"snc-pa-{name}-")
        try:
            CASES[name](work)
        finally:
            shutil.rmtree(work, ignore_errors=True)
    print("test_port_auth: ok")


if __name__ == "__main__":
    main()
