"""Kept connections on the slot-move path, witness side
(docs/KEPT_CONNECTIONS_MOVE_PATH_PROPOSAL.md, section 6), with three TLS witnesses:

  mark       an unmarked PLACEMENT SYNC leaves no witness link open and a
             marked one (SYNC MOVE) keeps them; both return the same STATE
  silent     one witness stopped: every marked SYNC succeeds on the other two
  local      the proposer's own acceptor is held after its promise is durable
             (DEBUG STALL-PROMISE): rounds finish on the two remote promises
  quorum     two remote acceptors held after their promises are durable: the
             first round fails, the promise files show its ballot while held,
             and a retry on a higher ballot succeeds within the deadline (one
             remote promise is enough, so the slower one may come later)
  rotation   a witness restarts with a renewed certificate while a client holds
             all of its kept slots ("NO keep full"): marked SYNCs succeed over
             one-shot dials"""
import os
import shutil
import signal
import socket
import sys
import tempfile
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_listen_exposure as lx  # noqa: E402
import test_port_auth as pa  # noqa: E402

KEPT_PER_PEER = 8


def ask(port, line, d, timeout=10.0):
    r = pa.tls_ask(port, line, d, timeout=timeout)
    assert r is not None, f"{line}: no reply"
    return r


def links_to(port):
    """ESTABLISHED connections whose remote end is port (/proc/net/tcp)."""
    n = 0
    with open("/proc/net/tcp") as f:
        next(f)
        for line in f:
            p = line.split()
            if p[3] == "01" and int(p[2].split(":")[1], 16) == port:
                n += 1
    return n


def promised(path):
    with open(path) as f:
        for line in f:
            w = line.split()
            if w[:2] == ["promised", "placement"]:
                return int(w[2])
    return 0


class Lab:
    def __init__(self, work):
        self.work = work
        self.pr = lx.Procs(work)
        self.ca = pa.CA(work)
        self.names = ["w0", "w1", "w2"]
        self.ports = lx.free_ports(3)
        self.client = self.ca.issue("member", "node-t")
        self.peers = ",".join(f"{n}@127.0.0.1:{p}" for n, p in zip(self.names, self.ports))
        self.procs = [None] * 3
        for i in range(3):
            self.start(i, first=True)
        assert ask(self.ports[0], "PLACEMENT INIT map-1", self.client).startswith("OK")

    def start(self, i, first=False):
        n = self.names[i]
        d = self.ca.issue("member", n) if first else f"{self.ca.dir}/{n}"
        args = [lx.WITNESS, "--port", self.ports[i], "--state", f"{self.work}/{n}.state", "--id", i,
                "--peers", self.peers, "--debug", 1] + pa.tls_args(d)
        if first:
            args += ["--new-state", 1]
        self.procs[i] = self.pr.start(f"{n}-{time.time_ns()}", args)
        lx.wait(lambda: self.ports[i] in lx.listening(), f"witness {n}")

    def sync(self, i=0, mark=True):
        return ask(self.ports[i], "PLACEMENT SYNC MOVE" if mark else "PLACEMENT SYNC", self.client)

    def state(self, i):
        return f"{self.work}/{self.names[i]}.state"


def mark(lab):
    plain = lab.sync(mark=False)
    time.sleep(0.2)
    assert links_to(lab.ports[1]) == 0 and links_to(lab.ports[2]) == 0, "an unmarked SYNC kept a link"
    marked = lab.sync()
    assert plain == marked and plain.startswith("STATE "), (plain, marked)
    assert links_to(lab.ports[1]) >= 1 and links_to(lab.ports[2]) >= 1, "a marked SYNC kept no link"
    before = (links_to(lab.ports[1]), links_to(lab.ports[2]))
    for _ in range(10):
        assert lab.sync() == marked
    assert (links_to(lab.ports[1]), links_to(lab.ports[2])) == before, "kept links were not reused"


def silent(lab):
    want = lab.sync()
    lab.procs[2].send_signal(signal.SIGSTOP)
    try:
        for _ in range(20):
            assert lab.sync() == want
    finally:
        lab.procs[2].send_signal(signal.SIGCONT)
    assert lab.sync() == want


def local(lab):
    want = lab.sync()
    assert ask(lab.ports[0], "DEBUG STALL-PROMISE 1000 1", lab.client) == "OK"
    t = time.monotonic()
    assert lab.sync() == want
    assert time.monotonic() - t < 0.9, "the round waited for the held local promise"
    assert lab.sync() == want  # the held acceptor is still busy
    time.sleep(1.0)
    for _ in range(5):
        assert lab.sync() == want


def quorum(lab):
    want = lab.sync()
    first = [promised(lab.state(i)) for i in (1, 2)]
    for i in (1, 2):
        assert ask(lab.ports[i], "DEBUG STALL-PROMISE 1200 1", lab.client) == "OK"
    t = time.monotonic()
    got = []
    th = threading.Thread(target=lambda: got.append(lab.sync()))
    th.start()
    time.sleep(0.6)
    held = [promised(lab.state(i)) for i in (1, 2)]
    assert all(h > f for h, f in zip(held, first)), f"no durable promise while held: {first} -> {held}"
    th.join(timeout=10)
    elapsed = time.monotonic() - t
    assert got == [want], got
    assert elapsed < 3.0, f"retry took {elapsed:.2f} s"
    after = [promised(lab.state(i)) for i in (1, 2)]
    assert any(a > h for a, h in zip(after, held)), f"no retry on a higher ballot: {held} -> {after}"


def rotation(lab):
    want = lab.sync()
    assert links_to(lab.ports[1]) >= 1
    lab.procs[1].kill()
    lab.procs[1].wait()
    pa.sh(pa.CERTS, "issue", lab.ca.dir, "member", "w1", "--renew")
    lab.start(1)
    held, full = [], 0
    try:
        for _ in range(KEPT_PER_PEER):
            raw = socket.create_connection(("127.0.0.1", lab.ports[1]), timeout=5)
            s = pa.client_ctx(lab.client, "snc-witness/1").wrap_socket(raw)
            s.sendall(b"KEEP 1\n")
            r = s.recv(256).decode().strip()
            held.append(s)
            if r == "NO keep full":
                full += 1
            else:
                assert r == "OK keep", r
        assert full == 0, "slots filled before the client's eight"
        raw = socket.create_connection(("127.0.0.1", lab.ports[1]), timeout=5)
        s = pa.client_ctx(lab.client, "snc-witness/1").wrap_socket(raw)
        held.append(s)
        s.sendall(b"KEEP 1\n")
        assert s.recv(256).decode().strip() == "NO keep full"
        time.sleep(0.2)
        before = links_to(lab.ports[1])
        for _ in range(10):
            assert lab.sync() == want
        time.sleep(0.2)
        assert links_to(lab.ports[1]) == before, "a kept link was made past the cap"
    finally:
        for s in held:
            s.close()
    for _ in range(3):  # a refused KEEP is retried after 60 s (K0); one-shot until then
        assert lab.sync() == want


CASES = {"mark": mark, "silent": silent, "local": local, "quorum": quorum, "rotation": rotation}


def main():
    pick = sys.argv[2:] or list(CASES)
    for name in pick:
        work = tempfile.mkdtemp(prefix=f"snc-km-{name}-")
        lab = None
        try:
            lab = Lab(work)
            CASES[name](lab)
            print(f"{name}: ok")
        finally:
            if lab:
                lab.pr.stop()
            shutil.rmtree(work, ignore_errors=True)
    print("test_kept_move: ok")


if __name__ == "__main__":
    main()
