"""A cluster as an operator runs it: TLS with the certificates of tools/snc_certs.sh, witnesses that promote, and for every
process a choice of the engine at each start. What a node is started as follows docs/REPLICATION.md's runbook."""
import json
import os
import random
import signal
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.dirname(HERE)]
import load  # noqa: E402
from ports import free_ports  # noqa: E402

CERTS = os.path.join(HERE, "..", "..", "tools", "snc_certs.sh")
SHARDS = 2


def wait(cond, what, timeout=90, every=0.05):
    end = time.time() + timeout
    while time.time() < end:
        if v := cond():
            return v
        time.sleep(every)
    raise AssertionError(f"timed out after {timeout} s: {what}")


class Cluster:
    """`engines`: name -> {"server", "witness", "ctl"} paths. Node 2g+1 and, in a pair, 2g+2 are group g."""

    def __init__(self, work, engines, groups=2, pair=True, seed=1, engine=None, args=(), keep_links=True,
                 shards=SHARDS, objects=20000, checkpoint_s=5, tls=True, place=lambda name: ([], [])):
        """`place`: for a process, what goes before its command, and a server's --cpus."""
        self.shards, self.objects, self.checkpoint_s, self.with_tls, self.place = shards, objects, checkpoint_s, tls, place
        self.work, self.engines, self.r, self.more = work, engines, random.Random(f"cluster {seed}"), list(args)
        self.keep_links = keep_links
        self.pair, self.procs, self.engine, self.logs = pair, {}, {}, f"{work}/logs"
        self.clients, self.turn, self.single, self.forced, self.held = [], 0, 0, 0, 0
        os.makedirs(self.logs)
        self.log = load.Log(f"{self.logs}/cluster")
        first = engine or sorted(engines)[0]
        self.members = [[2 * g + 1, 2 * g + 2] if pair else [g + 1] for g in range(groups)]
        nodes = [k for m in self.members for k in m]
        ports = free_ports(3 + 5 * len(nodes), span=shards)
        self.wports = ports[:3]
        self.ports = {k: dict(zip(("admin", "link", "client", "repl", "seed"), ports[3 + 5 * i:])) for i, k in enumerate(nodes)}
        if tls:
            self.sh(CERTS, "ca", f"{work}/ca", "lab")
        for role, name in tls * [("operator", "op"), ("client", "app"), *(("member", f"w{i}") for i in range(3)),
                           *(("member", f"node-{k}") for k in nodes)]:
            self.sh(CERTS, "issue", f"{work}/ca", role, name)
        self.control = ",".join(f"w{i}@127.0.0.1:{p}" for i, p in enumerate(self.wports))
        self.net = self.net_of("op")
        for i in range(3):
            self.witness(i, first, "--new-state", "1")
        self.ctl("--placement-v2", "init", "--nodes", ",".join(f"{k}@127.0.0.1:{self.ports[k]['admin']}" for k in nodes),
                 "--groups", ",".join(f"{shards}:" + "+".join(f"{k}/{self.ports[k]['link']}/{self.ports[k]['client']}"
                                                             for k in m) for m in self.members), ok=None)
        self.authority = self.ctl("lease-authority", ok=None)
        for m in self.members:
            for k in reversed(m):
                self.spawn(k, first, *(["--standby", self.ports[k]["repl"]] if k != m[0] else []))
                wait(lambda: self.health(k), f"node {k} up")
        self.ready()
        for slot, group in enumerate(self.placement()["slots"]):
            self.log("owner", load.now(), 0, slot, group)

    @staticmethod
    def sh(*args):
        r = subprocess.run([str(a) for a in args], capture_output=True, text=True)
        assert r.returncode == 0, (args, r.stdout, r.stderr)
        return r.stdout.strip()

    def tls(self, name):
        return ["--tls-dir", f"{self.work}/ca/{name}", "--cluster-name", "lab"] if self.with_tls else []

    def net_of(self, name):
        return load.Net({"certs": self.with_tls and f"{self.work}/ca/{name}"})

    # ---- processes ----

    def run(self, name, engine, args):
        out = open(f"{self.work}/{name}.log", "a")
        print(f"--- {engine}: {' '.join(map(str, args[1:]))}", file=out, flush=True)
        args = [str(a) for a in self.place(name)[0] + args]
        self.procs[name], self.engine[name] = subprocess.Popen(args, stdout=out, stderr=out), engine

    def witness(self, i, engine, *more):
        groups = []
        for g, m in enumerate(self.members if self.pair else []):
            groups += ["--group", f"{g}=" + ",".join(f"node-{k}@127.0.0.1:{self.ports[k]['admin']}" for k in m)]
        self.run(f"w{i}", engine, [self.engines[engine]["witness"], "--port", self.wports[i], "--state", f"{self.work}/w{i}.state",
                                   "--id", i, "--peers", self.control, "--failover-ms", 1000, "--poll-ms", 100, *groups,
                                   *self.tls(f"w{i}"), *more])
        wait(lambda: self.ask(self.wports[i], "HEALTH", "snc-witness/1", "w0" if i else "w1"), f"witness {i} up")

    def peer(self, k):
        m = self.members[self.group(k)]
        return m[1 - m.index(k)] if self.pair else None

    def group(self, k):
        return next(g for g, m in enumerate(self.members) if k in m)

    def spawn(self, k, engine, *more):
        p, peer = self.ports[k], self.peer(k)
        args = [self.engines[engine]["server"], "--shards", self.shards, "--objects", self.objects, "--data-dir", f"{self.work}/n{k}",
                "--control", self.control, "--node-id", k, "--admin-port", p["admin"], "--checkpoint-s", self.checkpoint_s,
                *self.place(f"n{k}")[1],
                *(["--links-generation-file", f"{self.work}/n{k}.links"] if self.keep_links else []), "--lease-authority", self.authority, *self.tls(f"node-{k}"), *self.more]
        if peer:
            args += ["--witness", self.control, "--replica-of", f"node-{peer}@127.0.0.1:{self.ports[peer]['repl']}",
                     "--replica-timeout-ms", 1000, "--seed-port", p["seed"]]
        self.run(f"n{k}", engine, args + list(more))

    def stop(self, name, how=signal.SIGKILL):
        p = self.procs[name]
        if p.poll() is None:
            p.send_signal(how)
        try:
            p.wait(60)
        except subprocess.TimeoutExpired:
            raise AssertionError(f"{name} did not stop on {how.name}") from None

    def close(self):
        for p in [*self.procs.values(), *self.clients]:
            if p.poll() is None:
                p.send_signal(signal.SIGCONT)
                p.kill()
            p.wait()

    # ---- what it says ----

    def ask(self, port, line, alpn="snc-admin/1", cert="op"):
        """One line to an admin or a witness port; None without an answer."""
        net = self.net if cert == "op" else self.net_of(cert)
        try:
            c = load.Conn(net, port, alpn)
        except OSError:
            return None
        try:
            c.s.sendall(f"{line}\n".encode())
            return c.f.readline().decode().strip() or None
        except OSError:
            return None
        finally:
            c.close()

    def fields(self, k, verb):
        return dict(x.split("=", 1) for x in (self.ask(self.ports[k]["admin"], verb) or "").split() if "=" in x)

    def health(self, k):
        return self.fields(k, "HEALTH")

    def serves(self, k):
        return self.health(k).get("role") in ("p", "n")

    def primary(self, g):
        return next((k for k in self.members[g] if self.serves(k)), None)

    def record(self, g):
        """(the node that the witnesses have on record as primary, its term, whether its standby may be promoted)"""
        uuid = self.placement()["spaces"][g]
        k = self.members[g][0]
        line = f"SLOT {uuid} 127.0.0.1:{self.ports[k]['admin']} {g}"
        for p in self.wports:
            f = (self.ask(p, line, "snc-witness/1", f"node-{k}") or "").split()
            if f[:1] == ["SLOT"]:
                return self.members[g][int(f[4])], int(f[3]), f[5] == "0"
        raise AssertionError("no witness majority answers")

    def ready(self, g=None):
        """Every group has its two copies, and its witnesses would promote."""
        def ha(g):
            k = self.primary(g)
            return k and (not self.pair or self.fields(k, "STATUS").get("achievable") == "ha")
        for g in range(len(self.members)) if g is None else [g]:
            wait(lambda: ha(g), f"group {g} ready", 120)

    # ---- the operator ----

    def ctl(self, *args, ok="DONE", timeout=100):
        """The tools take turns. The output; with ok, it must be that."""
        self.turn += 1
        names = sorted(self.engines)
        tool = self.engines[names[self.turn % len(names)]]["ctl"]
        r = subprocess.run([tool, *self.tls("op"), "--control", self.control, *map(str, args)], capture_output=True, text=True,
                           timeout=timeout)
        out = r.stdout.strip()
        with open(f"{self.work}/ctl.log", "a") as f:
            print(f"--- {tool} {' '.join(map(str, args))}\n{r.stderr}{out}", file=f)
        assert r.returncode == 0 if ok is None else out.startswith(ok), f"{tool} {args}: {out}\n{r.stderr}"
        return out

    def placement(self):
        """Of the map's text: its epoch, each slot's group, and each group's space."""
        f = dict(x.split("=", 1) for x in self.ctl("get", ok=None).split() if "=" in x)
        slots = [int(g) for part in f["slots"].split(",") for g, n in [part.split("*")] for _ in range(int(n))]
        return {"epoch": int(f["epoch"]), "slots": slots, "spaces": [g.split("/")[1] for g in f["groups"].split(",")]}

    def bring_up(self, k, engine, rejoin=False):
        """Starts a node that stopped, as the witnesses' record says, again and again as a supervisor does, until its group is
        ready. `engine`: a name, or a function that gives one for each start."""
        g, end, alone = self.group(k), time.time() + 120, 0
        pick = engine if callable(engine) else lambda: engine
        if not self.pair:
            self.spawn(k, pick())
            return wait(lambda: self.serves(k), f"node {k} serves", 120)
        peer = self.peer(k)
        while time.time() < end:
            for n in (k, peer):
                if self.procs[f"n{n}"].poll() is None:
                    continue
                named, term, _ = self.record(g)
                other = self.peer(n)
                if n != named and self.procs[f"n{n}"].returncode in (8, 10) and self.serves(other):
                    # Step 3: held for a conflict with a copy that was promoted meanwhile. Its directory is cleared.
                    self.held += 1
                    os.rename(f"{self.work}/n{n}", f"{self.work}/n{n}.stale-held")
                if n == named and self.procs[f"n{n}"].returncode in (6, 7):
                    # Step 5: its promotion was decided, and it stopped before it was told.
                    self.forced += 1
                    self.spawn(n, pick(), "--standby", self.ports[n]["repl"])
                    wait(lambda: self.health(n) or self.procs[f"n{n}"].poll() is not None, f"node {n} up")
                    said = self.ask(self.ports[n]["admin"], f"PROMOTE FORCE {term}")
                    assert said == "OK", f"node {n}: PROMOTE FORCE {term}: {said}"
                elif n == named:
                    # Step 1 of the runbook, when the other copy can only come from this one.
                    single = ["--resume-single-copy", term] if alone > 3 else []
                    self.single += bool(single)
                    self.spawn(n, pick(), *single)
                elif self.was_standby(n):
                    self.spawn(n, pick(), "--standby", self.ports[n]["repl"])
                elif self.serves(other):
                    o = self.ports[other]
                    self.spawn(n, pick(), "--rejoin", f"{self.ports[n]['repl']},node-{other}@127.0.0.1:{o['admin']},"
                                                      f"node-{other}@127.0.0.1:{o['seed']}")
            time.sleep(0.2)
            named, *_ = self.record(g)
            code = self.procs[f"n{named}"].poll()
            if code == 11 and self.procs[f"n{self.peer(named)}"].poll() is not None:
                alone += 1
            if self.primary(g) and self.fields(self.primary(g), "STATUS").get("achievable") == "ha":
                return self.clean(k)
        raise AssertionError(f"group {g} is not ready 120 s after node {k} went down")

    def was_standby(self, k):
        """By the role that its directory has on record: none if it is gone, or was only begun."""
        try:
            with open(f"{self.work}/n{k}/role", "rb") as f:
                return b"standby" in f.read()
        except FileNotFoundError:
            return False

    def clean(self, k):
        for d in os.listdir(self.work):
            if d.startswith(f"n{k}.stale-"):
                self.sh("rm", "-rf", f"{self.work}/{d}")

    def moved(self, slot, out):
        """Logs a move that ended, and what the placement now says."""
        p = self.placement()
        self.log("owner", load.now(), p["epoch"], slot, p["slots"][slot])
        if out == "DONE":
            self.log("reached", load.now(), "moves")

    # ---- its clients ----

    def start_clients(self, workers=4, each=4, pause=0.0):
        """Accounts of each worker in a slot of every group, so that slots move and transfers cross."""
        conn = [load.Port(self.net, self.ports[self.primary(g)]["client"]) for g in range(len(self.members))]
        args = load.struct.pack("<qQBB6s64s96s", 1 << 40, 1, 1, 1, b"", b"e", b"n")

        def create(g, near=load.NOBODY):
            said = wait(lambda: (x := conn[g].call(load.CREATE, load.ACCOUNT, near, args))[0] == "OK" and x, "an account")
            return said[3]
        accounts = []
        for _ in range(workers):
            first = [create(g) for g in range(len(conn))]
            accounts.append([*first, *(create(i % len(conn), first[i % len(conn)]) for i in range(each - len(first)))])
        self.slots = sorted({load.slot_of(a) for w in accounts for a in w})
        owner = self.placement()["slots"]
        config = {"certs": f"{self.work}/ca/app", "seed": self.r.random(), "logs": self.logs, "shards": self.shards, "pause": pause,
                  "groups": [[{"id": k, **self.ports[k]} for k in m] for m in self.members],
                  "owner": {s: owner[s] for s in self.slots}, "accounts": [[a.hex() for a in w] for w in accounts]}
        with open(f"{self.work}/config.json", "w") as f:
            json.dump(config, f)
        with open(f"{self.work}/config-op.json", "w") as f:
            json.dump({**config, "certs": f"{self.work}/ca/op"}, f)
        me = os.path.join(HERE, "load.py")
        out = open(f"{self.work}/clients.log", "a")
        for args in [*(["config.json", "work", str(i)] for i in range(workers)), ["config-op.json", "watch"]]:
            self.clients.append(subprocess.Popen([sys.executable, me, f"{self.work}/{args[0]}", *args[1:]], stdout=out, stderr=out))

    def check_clients(self):
        for p in self.clients:
            assert p.poll() is None, "a client ended: " + open(f"{self.work}/clients.log").read()[-3000:]

    def end_clients(self):
        for p in self.clients[:-1]:
            p.send_signal(signal.SIGTERM)
        for p in self.clients[:-1]:
            assert p.wait(200) == 0, open(f"{self.work}/clients.log").read()[-3000:]
        self.clients[-1].send_signal(signal.SIGTERM)
        assert self.clients[-1].wait(60) == 0
        self.clients = []
