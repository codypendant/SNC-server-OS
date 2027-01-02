#!/usr/bin/env python3
"""Gate 7 of docs/RUST_DEFAULT_PLAN.md: the operator documents are followed step by step. The commands are taken out of
the documents and run as they stand there, but for hosts, ports and directories.

  papers.py CXX RUST [CASE ...]

CXX is a C++ build directory, RUST one with snc_rs_server, snc_rs_witness and snc_rs_ctl. No other program of SNC is used.

  readme   README, "Running it", with the Rust programs
  cluster  CLUSTER, "Starting from the control plane", with the Rust programs
  change   ENGINE_CHANGE over and back with a cluster under load, on the directories that gate 2 leaves: change.py has
           just had its round on them, broken off by kills. The cluster serves on, and check.py judges the clients' logs
  single   the same with a node that stands alone
  backup   BACKUP_RESTORE with a static pair: a backup taken before the change and one taken after, each restored with
           each engine
  lost     REPLICATION, "Retention": a standby reported `repl_lost`, with each engine

The runbook of REPLICATION is followed by test_restart_yield.py, test_promote_guard.py, test_empty_primary.py and
test_backup_restore.py."""
import contextlib
import os
import re
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import textwrap
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.dirname(HERE)]
CXX, RUST, *ONLY = [os.path.abspath(a) for a in sys.argv[1:3]] + sys.argv[3:]
BIN = tempfile.mkdtemp(prefix="snc-papers-bin-")
sys.argv[1:] = [BIN]  # the modules below read their build directory there
import change  # noqa: E402
import check  # noqa: E402
import test_async_failover as af  # noqa: E402
import test_backup_restore as br  # noqa: E402
import test_fail_closed as fc  # noqa: E402
from cluster import Cluster, wait  # noqa: E402
from ports import free_ports  # noqa: E402

TERM = signal.SIGTERM


def block(doc, has):
    """The one block of commands in DOC that holds HAS."""
    text = open(os.path.join(HERE, "..", "..", doc)).read()
    found = [b for b in re.findall(r"^ *```[^\n]*\n(.*?)^ *```$", text, re.M | re.S) if has in b]
    assert len(found) == 1, (doc, has, found)
    return textwrap.dedent(found[0])


def sh(script, **names):
    """What the commands print; each must succeed."""
    env = {**os.environ, "PATH": f"{BIN}:{os.environ['PATH']}", "BIN": BIN, "CXX": CXX, "RUST": RUST, **names}
    r = subprocess.run(["bash", "-euo", "pipefail", "-c", script], env=env, capture_output=True, text=True, timeout=60)
    assert r.returncode == 0, (script, r.stdout, r.stderr)
    return r.stdout


def names(engine):
    sh(block("docs/ENGINE_CHANGE.md", {"cxx": "$CXX/snc_$x", "rust": "$RUST/snc_rs_$x"}[engine]))


def runs(pid, engine):
    exe = os.readlink(f"/proc/{pid}/exe")
    assert ("snc_rs_" in exe) == (engine == "rust"), (exe, engine)


@contextlib.contextmanager
def started():
    procs = []
    try:
        yield procs
    finally:
        for p in procs:
            p.stop()


def serves(port):
    a = br.create(port)
    br.deposit(port, a)
    assert br.bal(port, a) == 1001


def readme():
    names("rust")
    text = block("README.md", "./build/snc_witness").replace("\\\n", "").replace("./build/", f"{BIN}/")
    line = {x: re.search(rf"^.*{BIN}/{x} .*$", text, re.M)[0] for x in ("snc_witness", "snc_ctl", "snc_server")}
    work = tempfile.mkdtemp(prefix="snc-papers-")
    with started() as procs:
        procs.append(af.Proc(line["snc_witness"].replace("/tmp/snc-auth", f"{work}/auth").rstrip(" &").split()))
        wait(lambda: af.ask(7500, "HEALTH"), "the witness is up")
        auth = sh(line["snc_ctl"] + "; echo $AUTH").strip()
        procs.append(af.Proc(line["snc_server"].replace("$AUTH", auth).rstrip(" &").split()))
        wait(lambda: af.wait_port(7401, 1), "both shards listen", 20)
        serves(7400)
        for p in procs:
            runs(p.p.pid, "rust")
    shutil.rmtree(work)


def cluster():
    names("rust")
    work = tempfile.mkdtemp(prefix="snc-papers-")
    w, admin = free_ports(3), free_ports(3)
    link, client, repl = free_ports(3, span=4), free_ports(3, span=4), free_ports(1, span=4)[0]
    text = block("docs/CLUSTER.md", "--new-state 1").replace("\\\n", "")
    for i in range(3):
        text = text.replace(f"H{i}:9000", f"127.0.0.1:{w[i]}").replace(f"H{'ABC'[i]}:7100", f"127.0.0.1:{admin[i]}")
        text = text.replace(f"{i + 1}/7200/7000", f"{i + 1}/{link[i]}/{client[i]}")
    witness, init, server = [next(x for x in text.splitlines() if x.startswith(p)).split("#")[0].split()
                             for p in ("snc_witness", "snc_ctl", "snc_server")]
    with started() as procs:
        for i in range(3):
            here = {"9000": str(w[i]), "w0": f"{work}/w{i}", "0": str(i)}
            procs.append(af.Proc([here.get(a, a) for a in [f"{BIN}/{witness[0]}", *witness[1:]]]))
        for i in range(3):
            wait(lambda: af.ask(w[i], "HEALTH"), f"witness {i} is up")
        sh(" ".join(init))
        control = init[init.index("--control") + 1]
        assert sh(f"snc_ctl --control {control} get").startswith("v")
        auth = sh(f"snc_ctl --control {control} lease-authority").strip()
        for i, more in ((1, ["--standby", str(repl)]), (0, ["--replica-of", f"127.0.0.1:{repl}", "--replica-timeout-ms", "0"]),
                        (2, [])):
            here = {"1": str(i + 1), "d1": f"{work}/d{i + 1}"}
            args = [here.get(a, a) for a in server[1:] if a != "..."]
            procs.append(af.Proc([f"{BIN}/{server[0]}", *args, "--lease-authority", auth, "--admin-port", str(admin[i]), *more]))
            wait(lambda: af.ask(admin[i], "HEALTH"), f"node {i + 1} is up")
        wait(lambda: br.kv(admin[0], "STATUS").get("achievable") == "ha", "group 0 has two copies")
        serves(client[0])
        serves(client[2])
        for p in procs:
            runs(p.p.pid, "rust")
    shutil.rmtree(work)


def follow(c, engine):
    """ENGINE_CHANGE, "Over to Rust" or "Back to C++"."""
    names(engine)
    ask = {"CONTROL": c.control, "TLS": " ".join(c.tls("op"))}
    before = sh(block("docs/ENGINE_CHANGE.md", "lease-authority"), **ask)
    for i in range(3):
        c.stop(f"w{i}", TERM)
        c.witness(i, "bin")
    for g, m in enumerate(c.members):
        first = c.primary(g)
        for k in sorted(m, key=lambda k: k == first):
            c.stop(f"n{k}", TERM)
            c.bring_up(k, "bin")
            c.check_clients()
    assert sh(block("docs/ENGINE_CHANGE.md", "lease-authority"), **ask) == before
    for name, p in c.procs.items():
        runs(p.pid, engine)
    want = "ha" if c.pair else "local"
    for g in range(len(c.members)):
        assert c.fields(c.primary(g), "STATUS")["achievable"] == want


def over_and_back(shape, groups):
    work = tempfile.mkdtemp(prefix="snc-papers-")
    builds = {x: CXX for x in ("server", "witness", "ctl")}, {x: RUST for x in ("server", "witness", "ctl")}
    engines = {"a": {x: f"{d}/snc_{x}" for x, d in builds[0].items()}, "b": {x: f"{d}/snc_rs_{x}" for x, d in builds[1].items()}}
    c = Cluster(work, engines, groups=groups, pair=shape == "change", engine="a")
    try:
        c.start_clients()
        run = change.Change(c, 1)
        for to in ("b", "a"):
            run.direction(to, broken=True)
        c.engines = {"bin": {x: f"{BIN}/snc_{x}" for x in ("server", "witness", "ctl")}}
        for engine in ("cxx", "rust", "cxx", "rust"):
            follow(c, engine)
            if groups > 1:
                run.move()
            run.say(f"followed the page to {engine}")
        time.sleep(2)
        c.ready()
        c.end_clients()
        need = {**run.need, "operations": 100, "served": 50}
        assert check.check([f"{c.logs}/{f}" for f in sorted(os.listdir(c.logs))], need) == 0, work
    finally:
        c.close()
    shutil.rmtree(work)


class Pair(br.Static):
    """A static pair as BACKUP_RESTORE asks for it."""

    def __init__(self):
        self.seed = free_ports(1)[0]
        super().__init__(sync0=True)
        self.p_args += ["--seed-port", str(self.seed)]
        self.restart()

    def node(self, which):
        args, admin = (self.p_args, self.p_adm) if which == "P" else (self.s_args, self.s_adm)
        setattr(self, which, self.start(args, admin))

    def restart(self):
        for x in "SP":
            self.stop(getattr(self, x))
            self.node(x)
        self.synced()

    def reseed(self):
        """Its standby gets a new copy from the primary."""
        shutil.rmtree(self.sdir)
        self.S = self.start([*self.s_args, "--seed-from", f"127.0.0.1:{self.seed}"], self.s_adm)


def backup():
    doc = "docs/BACKUP_RESTORE.md"
    names("cxx")
    g = Pair()
    try:
        a = br.create(g.p_cli)
        stages, ids = {}, [a]

        def take(name, balance):
            g.synced()
            assert br.kv(g.p_adm, "STATUS")["degraded"] == "0"
            g.stop(g.S)
            at = {"DIR": g.sdir, "STAGE": f"{g.work}/{name}"}
            sh(re.sub(r"\b(DIR|STAGE)\b", r"$\1", block(doc, "cp -a --reflink=never DIR STAGE ").splitlines()[0]), **at)
            said = sh(re.sub(r"\bSTAGE\b", "$STAGE", block(doc, "STAGE/superblock.a")), **at)
            stages[name] = at["STAGE"], balance, re.search(r"file=(\w+)", said)[1]
            g.node("S")
            g.synced()
            br.deposit(g.p_cli, a)
            ids.append(br.create(g.p_cli))

        br.deposit(g.p_cli, a)
        take("before", 1001)
        names("rust")
        g.restart()
        take("after", 1002)
        assert br.bal(g.p_cli, a) == 1003
        for name, engine in (("before", "rust"), ("after", "cxx"), ("before", "cxx"), ("after", "rust")):
            stage, balance, pinned = stages[name]
            names(engine)
            said = sh(re.sub(r"W1:PORT\S*", f"127.0.0.1:{g.lport}", block(doc, "lease-authority")))
            assert said.strip() == pinned, (said, pinned)
            g.stop(g.S)
            g.stop(g.P)
            sh(re.sub(r"\b(DIR|STAGE)\b", r"$\1", block(doc, "rm -rf DIR")), DIR=g.pdir, STAGE=stage)
            assert not os.path.exists(f"{g.pdir}/history")
            g.node("P")
            assert g.P.wait_for("new history", 5), g.P.text()
            g.reseed()
            g.synced()
            assert br.bal(g.p_cli, a) == balance
            br.deposit(g.p_cli, a)
            ids.append(br.create(g.p_cli))
            assert ids == sorted(set(ids), key=lambda i: struct.unpack("<QQ", i)), ids
            for p in (g.P, g.S):
                runs(p.p.pid, engine)
            print(f"backup taken {name} the change, restored with {engine}: {balance}, and its standby seeded", flush=True)
    finally:
        g.close()


def lost():
    for engine in ("cxx", "rust"):
        names(engine)
        g = Pair()
        try:
            a = br.create(g.p_cli)
            g.synced()
            g.stop(g.S)
            g.stop(g.P)
            shutil.copytree(g.pdir, f"{g.work}/old")
            g.node("P")
            g.node("S")
            br.deposit(g.p_cli, a)
            g.synced()
            g.stop(g.P)
            # The primary's disk is set back by hand, which no document allows: its standby is then ahead.
            shutil.rmtree(g.pdir)
            shutil.move(f"{g.work}/old", g.pdir)
            g.node("P")
            wait(lambda: br.kv(g.p_adm, "GAUGES").get("repl_lost") == "1" or "reseed" in g.P.text(), "the standby is lost")
            g.stop(g.S)
            g.reseed()
            time.sleep(2)
            assert br.kv(g.p_adm, "STATUS")["achievable"] != "ha", "the document says that the primary dials nobody"
            g.stop(g.P)
            g.node("P")
            wait(lambda: br.kv(g.p_adm, "STATUS").get("achievable") == "ha", "two copies again")
            br.deposit(g.p_cli, a)
        finally:
            g.close()


CASES = {"readme": readme, "cluster": cluster, "change": lambda: over_and_back("change", 2),
         "single": lambda: over_and_back("single", 1), "backup": backup, "lost": lost}
try:
    for name in ONLY or CASES:
        t = time.time()
        CASES[name]()
        print(f"{name}: OK, {time.time() - t:.0f} s", flush=True)
finally:
    shutil.rmtree(BIN)
