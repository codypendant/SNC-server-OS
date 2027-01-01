"""All-TLS variant of the process tests (tests/tls_suite.sh): every snc binary a
test starts gets a certificate of its role, and every peer it dials a name."""
import atexit
import os
import shutil
import socket
import ssl
import subprocess
import sys
import tempfile
import threading

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CERTS = os.path.join(ROOT, "tools", "snc_certs.sh")
# One CA for a test and the Python processes it starts (bench/durability/snc.py check runs a server that
# dials the test's witness).
_dir = os.environ.get("SNC_TLSSUITE_DIR")
if not _dir:
    _dir = os.environ["SNC_TLSSUITE_DIR"] = tempfile.mkdtemp(prefix="snc-tlssuite-")
    atexit.register(shutil.rmtree, _dir, True)
_issued = {}
_ports = {}  # port -> certificate name of the server or witness that listens on it
_popen = subprocess.Popen.__init__


def _sh(*a):
    p = subprocess.Popen.__new__(subprocess.Popen)
    _popen(p, list(a), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if p.wait() != 0:
        raise RuntimeError(f"{a} failed")


_lock = threading.Lock()


def cert(role, name):
    with _lock:
        return _cert(role, name)


def _cert(role, name):
    if not _issued and not os.path.exists(f"{_dir}/ca/ca.pem"):
        _sh(CERTS, "ca", f"{_dir}/ca", "lab")
    _issued["ca"] = True
    if name not in _issued and not os.path.exists(f"{_dir}/ca/{name}"):
        _sh(CERTS, "issue", f"{_dir}/ca", role, name)
    _issued[name] = role
    return f"{_dir}/ca/{name}"


_alias = {}  # a test's TCP proxy port -> the port it forwards to
_expected = {}  # port -> the name a process already dials it by, before anything listens there
_named_by_test = {}  # port -> the name a test gave it


def _owner(port):
    return _ports.get(_alias.get(port, port))


def _named(hp, prefix="n"):
    """NAME@HOST:PORT: the name of what listens there, else the name a
    process started later with that port will take."""
    if ":" not in hp:
        return hp
    try:
        port = int(hp.rsplit(":", 1)[1])
    except ValueError:
        return hp
    if "@" in hp:  # the test named it: what starts there later takes that name
        _named_by_test[_alias.get(port, port)] = hp.split("@", 1)[0]
        return hp
    name = _owner(port)
    if not name:
        name = _expected.setdefault(_alias.get(port, port), f"{prefix}-{_alias.get(port, port)}")
    return f"{name}@{hp}"


SERVER_DIALS = {"--replica-of", "--seed-from"}
WITNESS_DIALS = {"--witness", "--leases", "--control"}


def _rewrite(args):
    exe = os.path.basename(str(args[0]))
    a = [str(x) for x in args]
    if exe not in ("snc_server", "snc_witness", "snc_ctl", "net_bench", "snc_load") or "--tls-dir" in a:
        return None
    flag = lambda k: a[a.index(k) + 1] if k in a[:-1] else None
    own = []
    if exe == "snc_server":
        shards = int(flag("--shards") or 1)
        for k, span in (("--admin-port", 1), ("--port", shards), ("--standby", shards), ("--seed-port", 1)):
            if flag(k):
                own += [int(flag(k)) + i for i in range(span)]
        nid = flag("--node-id")
        name = f"node-{nid}" if nid else f"n-{own[0] if own else 0}"
        if flag("--cluster") and flag("--group") is not None:
            name = f"g{flag('--group')}m{flag('--member') or 0}"
        role = "member"
    elif exe == "snc_witness":
        own = [int(flag("--port"))] if flag("--port") else []
        role, name = "member", f"w-{own[0] if own else 0}"
    elif exe == "snc_ctl":
        role, name = "operator", "op"
    else:
        role, name = "client", "app"
    for i in range(1, len(a) - 1):
        k, v = a[i], a[i + 1]
        if exe == "snc_server" and k in SERVER_DIALS:
            a[i + 1] = _named(v)
        elif exe in ("snc_server", "snc_ctl") and k in WITNESS_DIALS:
            a[i + 1] = ",".join(_named(x, "w") for x in v.split(","))
        elif exe == "snc_server" and k == "--cluster":
            a[i + 1] = ",".join("|".join(m if "@" in m or ":" not in m else f"g{g}m{n}@{m}" for n, m in enumerate(grp.split("|")))
                                for g, grp in enumerate(v.split(",")))
        elif exe == "snc_server" and k == "--rejoin":
            p = v.split(",")
            a[i + 1] = ",".join([p[0]] + [_named(x) for x in p[1:]])
        elif exe == "snc_witness" and k in ("--primary", "--standby"):
            a[i + 1] = _named(v)
        elif exe == "snc_witness" and k == "--group" and "=" in v:
            g, rest = v.split("=", 1)
            a[i + 1] = g + "=" + ",".join(_named(x) for x in rest.split(","))
        elif exe == "snc_witness" and k == "--peers":
            a[i + 1] = ",".join(_named(x, "w") for x in v.split(","))
    name = next((d[p] for d in (_named_by_test, _expected) for p in own if p in d), name)
    for p in own:
        _ports[p] = name
    at = 2 if exe in ("snc_load", "snc_ctl") and len(a) > 1 and not a[1].startswith("--") else 1
    return a[:at] + ["--tls-dir", cert(role, name), "--cluster-name", "lab"] + a[at:]


def _init(self, args, *rest, **kw):
    r = _rewrite(args) if isinstance(args, (list, tuple)) and args else None
    if r is None:
        return _popen(self, args, *rest, **kw)
    _popen(self, r, *rest, **kw)


_connect = socket.create_connection
_ctx = {}


class _Lazy:
    """Goes TLS on the first send, unless that send already is TLS (a test's
    TCP proxy forwarding a process's own handshake)."""

    def __init__(self, s, member=False):
        self._s, self._up, self._member = s, False, member

    def _first(self, data):
        if not self._up:
            self._up = True
            if bytes(data[:1]) != b"\x16":
                self._s = _context(self._member).wrap_socket(self._s)

    def send(self, data, *a):
        self._first(data)
        return self._s.send(data, *a)

    def sendall(self, data, *a):
        self._first(data)
        return self._s.sendall(data, *a)

    def __getattr__(self, k):
        return getattr(self._s, k)

    def __enter__(self):
        return self

    def __exit__(self, *a):
        self._s.close()


def _context(member):
    """An operator, or a member for a witness (its acceptor verbs are members' only)."""
    if member not in _ctx:
        d = cert("member", "w-test") if member else cert("operator", "op-test")
        c = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        c.check_hostname = False
        c.load_verify_locations(f"{d}/ca.pem")
        c.load_cert_chain(f"{d}/cert.pem", f"{d}/key.pem")
        c.set_alpn_protocols(["snc-client/1", "snc-admin/1", "snc-witness/1"])
        _ctx[member] = c
    return _ctx[member]


def _create_connection(address, *a, **kw):
    """A test's own connection: TLS as an operator, unless its first bytes
    already are TLS. Ports the map assigns are not known here, so every
    connection goes this way; a test's own servers accept TLS only (_Served)."""
    s = _connect(address, *a, **kw)
    s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    return _Lazy(s, (_owner(address[1]) or "").startswith("w-"))


_ALPN = ["snc-repl/3", "snc-seed/1", "snc-link/1", "snc-witness/1", "snc-admin/1", "snc-client/1"]
_proxies = set()  # listening ports a test forwards to a process: its bytes pass through untouched
_witnesses = set()
_accept = socket.socket.accept


def proxy(listen_port, target_port):
    """A test's TCP proxy: dials to listen_port name what target_port runs."""
    _proxies.add(listen_port)
    _alias[listen_port] = target_port


def witness(port):
    """A test's own server on this port is a witness: w-PORT."""
    _witnesses.add(port)


class _Served(_Lazy):
    """A test's own server (a fake node or witness): TLS as n-PORT or w-PORT. A peer
    that starts in plaintext is closed, so a plaintext regression fails."""

    def __init__(self, s, port):
        super().__init__(s)
        self._port = port

    def _peek(self):
        if self._up:
            return
        self._up = True
        try:
            first = self._s.recv(1, socket.MSG_PEEK)
        except OSError:
            return
        if first != b"\x16":
            if first:
                sys.stderr.write(f"tls_suite: plaintext connection to the test's server on port {self._port}, closed\n")
            self._s.close()
            return
        d = cert("member", f"{'w' if self._port in _witnesses else 'n'}-{self._port}")
        c = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        c.verify_mode = ssl.CERT_REQUIRED
        c.load_verify_locations(f"{d}/ca.pem")
        c.load_cert_chain(f"{d}/cert.pem", f"{d}/key.pem")
        c.set_alpn_protocols(_ALPN)
        self._s = c.wrap_socket(self._s, server_side=True)

    def _first(self, data):
        self._peek()

    def recv(self, *a):
        self._peek()
        return self._s.recv(*a)

    def recv_into(self, *a):
        self._peek()
        return self._s.recv_into(*a)

    def makefile(self, *a, **kw):
        self._peek()
        return self._s.makefile(*a, **kw)


def _accept_tls(self):
    c, addr = _accept(self)
    port = self.getsockname()[1]
    if port in _proxies or port in _ports:
        return c, addr
    return _Served(c, port), addr


if os.environ.get("SNC_TEST_TLS"):
    socket.socket.accept = _accept_tls
    subprocess.Popen.__init__ = _init
    socket.create_connection = _create_connection
