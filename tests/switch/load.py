#!/usr/bin/env python3
"""The clients of docs/RUST_DEFAULT_PLAN.md 3.1, whose logs check.py judges. They know no more than a client may.

  load.py CONFIG work N   worker N: numbered deposits and transfers on its own accounts, one at a time, each sent again
                          with its number until something is known; some answers it throws away, and asks again
  load.py CONFIG watch    asks every node that may have an account, all the time, and logs who answered, in which term
                          and at which arrival of the slot

CONFIG is the JSON that cluster.py writes. SIGTERM: ends its batch, reads its accounts, and is done.
"""
import json
import os
import random
import signal
import socket
import ssl
import struct
import sys
import time

from check import BASE

MASK = 2**64 - 1
NAMES = ["OK", "E_NOT_FOUND", "E_TYPE_MISMATCH", "E_UNKNOWN_OP", "E_BAD_ARGS", "E_VERSION_CONFLICT", "E_APP", "E_TOO_LARGE",
         "E_NO_MEMORY", "E_OVERLOADED", "E_SHUTTING_DOWN", "E_STANDBY", "E_STALE", "E_REPLAYED_OLD", "E_NOT_OWNER",
         "E_WRONG_NODE", "E_MOVED", "E_FENCED", "E_MIGRATING", "E_LINEAGE", "E_SESSION_EXPIRED"]
EXEC, CREATE, DELETE, OPEN = 1, 2, 3, 7
DEPOSIT, BALANCE, TRANSFER, ACCOUNT = 1003, 1006, 1008, 256
SEQUENCED = REPLAYED = 4
NOBODY = b"\0" * 16
ELSEWHERE = ("E_STANDBY", "E_STALE", "E_FENCED", "E_SHUTTING_DOWN", "E_WRONG_NODE")
DIGITS = 7  # operations of one account in one batch
START = 1 << 60  # the balance of a new account: 2**18 batches neither empty nor fill it
ANSWER_S = 3
GIVE_UP_S = 120


def slot_of(oid):
    """XXH3-64 of the 16 bytes, its top 12 bits (docs/ROUTING.md)."""
    def swap(x):
        return int.from_bytes(x.to_bytes(8, "little"), "big")
    low, high = struct.unpack("<QQ", oid)
    low ^= 0x6782737bea4239b9
    high ^= 0xaf56bc3b0996523a
    product = low * high
    x = (16 + swap(low) + high + ((product & MASK) ^ (product >> 64))) & MASK
    x = (x ^ (x >> 37)) * 0x165667919e3779f9 & MASK
    return (x ^ (x >> 32)) >> 52


class Lost(Exception):
    """No answer, or not one of ours."""


class Conn:
    def __init__(self, net, port, alpn):
        s = socket.create_connection(("127.0.0.1", port), ANSWER_S)
        try:
            s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            self.s = net.context(alpn).wrap_socket(s)
            self.f = self.s.makefile("rb")
        except BaseException:
            s.close()
            raise

    def close(self):
        self.s.close()


class Net:
    def __init__(self, config):
        self.certs, self.contexts = config["certs"], {}

    def context(self, alpn):
        if alpn not in self.contexts:
            c = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
            c.check_hostname = False
            c.load_verify_locations(f"{self.certs}/ca.pem")
            c.load_cert_chain(f"{self.certs}/cert.pem", f"{self.certs}/key.pem")
            c.set_alpn_protocols([alpn])
            self.contexts[alpn] = c
        return self.contexts[alpn]


class Port(Conn):
    """One shard of one node."""

    def __init__(self, net, port):
        super().__init__(net, port, "snc-client/1")

    def call(self, kind, op=0, target=NOBODY, args=b"", flags=0):
        """(status, was it a replay, version, ID, result)"""
        try:
            self.s.sendall(struct.pack("<IBBHIIQ16sQ", 48 + len(args), kind, flags, 0, op, 0, 1, target, 0) + args)
            head = self.f.read(48)
            if len(head) < 48:
                raise Lost
            length, _, flags, status = struct.unpack_from("<IBBH", head)
            body = self.f.read(length - 48)
        except OSError:
            raise Lost from None
        return NAMES[status], bool(flags & REPLAYED), struct.unpack_from("<Q", head, 40)[0], head[24:40], body


class Admin(Conn):
    def __init__(self, net, port):
        super().__init__(net, port, "snc-admin/1")
        self.s.sendall(b"KEEP 1\n")
        if self.f.readline() != b"OK keep\n":
            raise Lost

    def ask(self, line):
        self.s.sendall(f"K 1 {line}\n".encode())
        said = self.f.readline()
        if not said:
            raise Lost
        return said.decode().split(" ", 1)[1].strip()


class Log:
    def __init__(self, path):
        self.f = open(path, "a", buffering=1)

    def __call__(self, *e):
        self.f.write(json.dumps(e, separators=(",", ":")) + "\n")


now = time.monotonic_ns


class Group:
    """Finds the primary of one group and keeps a connection to each of its shards. A connection counts once the node has
    shown that it serves as a primary there (docs/RETRIES.md, "Client side")."""

    def __init__(self, net, nodes):
        self.net, self.nodes, self.at, self.conns, self.why = net, nodes, 0, {}, {}

    def port(self, shard):
        if shard not in self.conns:
            c = Port(self.net, self.nodes[self.at]["client"] + shard)
            try:
                said = c.call(DELETE)[0]
                if said not in ("E_NOT_FOUND", "E_MOVED", "E_MIGRATING", "E_OVERLOADED"):
                    raise Lost(f"{said} to the first request")
            except Lost:
                c.close()
                raise
            self.conns[shard] = c
        return self.conns[shard]

    def other(self):
        """The next node, on new connections."""
        for c in self.conns.values():
            c.close()
        self.conns, self.at = {}, (self.at + 1) % len(self.nodes)
        time.sleep(0.03)

    def call(self, shard, *a, **kw):
        try:
            said = self.port(shard).call(*a, **kw)
        except (Lost, OSError) as e:
            self.why[self.nodes[self.at]["id"]] = repr(e)
            self.other()
            raise Lost from None
        if said[0] in ELSEWHERE:
            self.why[self.nodes[self.at]["id"]] = said[0]
            self.other()
            raise Lost
        return said


class Worker:
    def __init__(self, config, n):
        self.r = random.Random(f"{config['seed']} {n}")
        self.log, self.n, self.shards = Log(f"{config['logs']}/work{n}.{os.getpid()}"), n, config["shards"]
        self.groups = [Group(Net(config), nodes) for nodes in config["groups"]]
        self.owner = {int(s): g for s, g in config["owner"].items()}
        self.sessions, self.ops, self.over = {}, 0, False
        self.total, self.doubt = None, False  # of its accounts' balances; whether that is not sure
        self.accounts = [bytes.fromhex(a) for a in config["accounts"][n]]
        self.pause = config.get("pause", 0)
        self.stats = {}
        signal.signal(signal.SIGTERM, lambda *_: setattr(self, "over", True))

    def read(self, account):
        """(sent, answered, balance, version), from whoever has the slot now."""
        slot, end = slot_of(account), now() + GIVE_UP_S * 10**9
        while now() < end:
            sent = now()
            try:
                said = self.groups[self.owner[slot]].call(slot % self.shards, EXEC, BALANCE, account)
            except Lost:
                continue
            if said[0] == "OK":
                return sent, now(), struct.unpack_from("<q", said[4])[0], said[2]
            if said[0] == "E_MOVED":
                self.owner[slot] = (self.owner[slot] + 1) % len(self.groups)
            time.sleep(0.01)
        raise RuntimeError(f"account {account.hex()} can't be read for {GIVE_UP_S} s")

    def session(self, group, shard):
        if (group, shard) not in self.sessions:
            said = self.groups[group].call(shard, OPEN)
            if said[0] != "OK":
                raise Lost
            self.sessions[group, shard] = [said[3], 0]
        return self.sessions[group, shard]

    def run(self, op, source, target, amount):
        """One operation under one number, sent until its fate is known: done, refused or unknown."""
        slot, end = slot_of(source), now() + GIVE_UP_S * 10**9
        group, shard, mine, sent_once = None, slot % self.shards, None, False
        code, tail = (TRANSFER, target + struct.pack("<qQ", amount, 1)) if target else (
            DEPOSIT, struct.pack("<qQ", amount, 1))
        amounts = {source.hex(): -amount, target.hex(): amount} if target else {source.hex(): amount}
        first = now()
        while now() < end:
            try:
                if mine is None:
                    group = self.owner[slot]
                    mine = self.session(group, shard)
                    mine[1] += 1
                    args = mine[0] + struct.pack("<Q", mine[1]) + tail
                self.log("send", now(), op, amounts)
                again = sent_once
                sent_once, sent = True, now()
                said, replayed, version, *_ = self.groups[group].call(shard, EXEC, code, source, args, SEQUENCED)
            except (Lost, OSError):
                continue
            self.stats[said + (" again" if replayed else "")] = self.stats.get(said + (" again" if replayed else ""), 0) + 1
            versions = {} if replayed else {source.hex(): version}  # a repeat is answered with the version of its time
            if said == "OK" and not again and self.r.random() < 0.1:
                # As if that answer had been lost, sometimes with its connection. The log has it all the same.
                self.log("said", sent, now(), op, "done", versions)
                if self.r.random() < 0.5:
                    self.groups[group].other()
                continue
            if said == "OK":
                self.total += 0 if target else amount
                return self.log("said", sent, now(), op, "done", versions)
            if said == "E_OVERLOADED" and replayed:  # done, and its answer is not ready
                time.sleep(0.002)
                continue
            if said == "E_MOVED":
                self.owner[slot] = (self.owner[slot] + 1) % len(self.groups)
            if said in ("E_MOVED", "E_MIGRATING", "E_OVERLOADED"):  # never ran under this number, and never will
                self.log("said", sent, now(), op, "refused", {})
                return time.sleep(0.01)
            if said == "E_SESSION_EXPIRED":
                del self.sessions[group, shard]
            elif said != "E_REPLAYED_OLD":
                raise RuntimeError(f"operation {op}: {said}")
            self.doubt = True
            return self.log("said", sent, now(), op, "unknown", {})
        self.doubt = True
        print(f"worker {self.n}: gave up {op} at group {group}: {self.groups[group or 0].why}", flush=True)
        self.log("said", first, now(), op, "unknown", {})
        self.sessions.pop((group, shard), None)
        time.sleep(ANSWER_S)

    def batch(self):
        """Every account gets a few operations; then it is read until what was answered is there."""
        mine = {a: [] for a in self.accounts}  # the amounts left to each
        for a in mine:
            mine[a] = self.r.sample(range(DIGITS), DIGITS)
        for _ in range(len(mine) * DIGITS // 3):
            if self.over:
                break
            source, target = self.r.sample(self.accounts, 2)
            if self.accounts[0] in (source, target) or self.r.random() < 0.3:
                target = None  # the first account has deposits only
            free = set(mine[source]) & set(mine[target]) if target else set(mine[source])
            if free:
                exponent = self.r.choice(sorted(free))
                for a in (source, target) if target else (source,):
                    mine[a].remove(exponent)
                self.ops += 1
                self.run(f"{self.n}.{os.getpid()}.{self.ops}", source, target, BASE**exponent)
            if self.pause:
                time.sleep(self.pause)
        self.settle()

    def settle(self):
        """A credit arrives after its transfer's answer: reads until all that is known to have run is there, or for a minute.
        With an operation whose fate is not known: until nothing changed for 5 s."""
        end, before, since = time.time() + 60, None, time.time()
        while time.time() < end:
            reads = [self.read(a) for a in self.accounts]
            state = [r[2:] for r in reads]
            if state != before:
                before, since = state, time.time()
            if self.total is None or (time.time() - since > 5 if self.doubt else self.total == sum(r[2] for r in reads)):
                break
            time.sleep(0.05)
        for a, r in zip(self.accounts, reads):
            self.log("read", *r[:2], a.hex(), *r[2:])
        self.total, self.doubt = sum(r[2] for r in reads), False

    def main(self):
        self.settle()
        while not self.over:
            self.batch()
        print(f"worker {self.n}: {self.ops} operations, {self.stats}", flush=True)


class Watch:
    def __init__(self, config):
        self.log, self.net = Log(f"{config['logs']}/watch.{os.getpid()}"), Net(config)
        self.accounts = [(bytes.fromhex(a), slot_of(bytes.fromhex(a))) for w in config["accounts"] for a in w]
        self.nodes = [(n, g) for g, nodes in enumerate(config["groups"]) for n in nodes]
        self.shards, self.kept, self.over, self.later = config["shards"], {}, False, {}
        self.unsure = self.answers = 0
        signal.signal(signal.SIGTERM, lambda *_: setattr(self, "over", True))

    def conn(self, kind, port):
        if port not in self.kept:
            self.kept[port] = kind(self.net, port)
        return self.kept[port]

    def place(self, node, slot):
        """What the node says of itself and the slot: (its term, the slot's arrival)."""
        health = dict(x.split("=", 1) for x in self.conn(Admin, node["admin"]).ask("HEALTH").split() if "=" in x)
        info = self.conn(Admin, node["admin"]).ask(f"MOVE INFO {slot}")
        arrived = next(x for x in info.split() if x.startswith("arrived="))
        return int(health["term"]), int(arrived.split(":")[1])

    def look(self, node, group, account, slot):
        try:
            before = self.place(node, slot)
            port = self.conn(Port, node["client"] + slot % self.shards)
            sent = now()
            said = port.call(EXEC, BALANCE, account)
            answered = now()
            if said[0] != "OK":
                return
            try:
                after = self.place(node, slot)
            except (Lost, OSError, StopIteration, ValueError):
                after = None
            if before == after:
                self.answers += 1
                self.log("served", sent, answered, account.hex(), slot, group, node["id"], *before, said[2])
            else:  # an answer all the same, and it must not be older than one before it
                self.unsure += 1
                self.log("seen", sent, answered, account.hex(), said[2])
        except (Lost, OSError, StopIteration, ValueError, KeyError):
            for port in (node["admin"], *(node["client"] + s for s in range(self.shards))):
                if port in self.kept:
                    self.kept.pop(port).close()
            self.later[node["id"]] = time.monotonic() + 0.05

    def main(self):
        r = random.Random()
        while not self.over:
            account, slot = r.choice(self.accounts)
            for node, group in r.sample(self.nodes, len(self.nodes)):
                if time.monotonic() >= self.later.get(node["id"], 0):
                    self.look(node, group, account, slot)
            time.sleep(0.002)
        print(f"watch: {self.answers} answers, {self.unsure} whose term or epoch changed meanwhile", flush=True)


if __name__ == "__main__":
    config = json.load(open(sys.argv[1]))
    (Watch(config) if sys.argv[2] == "watch" else Worker(config, int(sys.argv[3]))).main()
