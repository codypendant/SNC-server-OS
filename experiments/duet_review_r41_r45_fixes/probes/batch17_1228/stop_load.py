#!/usr/bin/env python3
"""Duet probe for PR 814: stop under load. Usage:
stop_load.py BUILD SERVER RUNS [--sig TERM|INT] [--slow fsync|write|none] [--gc US] [--clients N] [--window W]
             [--second] [--stuck] [--seed S]
Each client owns one account (on a chosen shard) and connects to a port (same or other shard), pipelining deposits
of 1 with req_id = sequence number, mixing APPLIED / DURABLE (and reads). After the signal: exit code and time,
answers per client. Restart: balance = deposits that ran (they run in order per account). Prints per run:
sent, answered, durable-acked max, on-disk, ran-but-unanswered, answered-but-lost."""
import os, random, signal, socket, struct, subprocess, sys, threading, time
sys.path.insert(0, "/tmp/duet814/wt/tests")
import witness_state  # noqa
import test_fail_closed as fc  # noqa
from ports import free_ports  # noqa

a = sys.argv
BUILD, SERVER, RUNS = a[1], a[2], int(a[3])
def opt(k, d):
    return a[a.index(k) + 1] if k in a else d
SIG = {"TERM": signal.SIGTERM, "INT": signal.SIGINT}[opt("--sig", "TERM")]
SLOW = opt("--slow", "none")
GC = opt("--gc", "0")
NCL = int(opt("--clients", "12"))
WIN = int(opt("--window", "64"))
SECOND = "--second" in a
STUCK = "--stuck" in a
random.seed(int(opt("--seed", "1")))
SHARDS = 4
work = f"/tmp/duet814/run-{os.getpid()}"
os.makedirs(work)
auth = witness_state.Authority(BUILD, work)
LIB = "/tmp/duet814/out/probes/slow.so"


def deposit(rid, oid, flags):
    return struct.pack("<IBBHIIQ16sQ", 64, 1, flags, 0, fc.OP_DEPOSIT, 0, rid, oid, 0) + struct.pack("<qQ", 1, 1)


def read_req(rid, oid):
    return struct.pack("<IBBHIIQ16sQ", 48, 1, 0, 0, fc.OP_GET_BALANCE, 0, rid, oid, 0)


def start(args, env=None):
    p = subprocess.Popen([SERVER, *args], stdout=subprocess.PIPE, stderr=open(f"{work}/err.log", "a"), text=True,
                         env=env)
    for line in p.stdout:
        if line.startswith("space uuid "):
            threading.Thread(target=lambda: [None for _ in p.stdout], daemon=True).start()
            return p
    raise SystemExit(f"no start: {p.wait()} {open(work + '/err.log').read()[-2000:]}")


def stopwait(p, sig=signal.SIGTERM):
    p.send_signal(sig)
    return p.wait(60)


class Client:
    def __init__(self, port, oid):
        self.port, self.oid = port, oid
        self.kinds = {}  # rid -> 'a' applied, 'd' durable, 'r' read
        self.answered = {}  # rid -> (status, flags)
        self.end = None
        self.sent = 0
        self.sem = threading.Semaphore(WIN)
        self.stop = False

    def run(self):
        self.s = socket.create_connection(("127.0.0.1", self.port), 10)
        self.s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        threading.Thread(target=self.reader, daemon=True).start()
        rid = 0
        try:
            while not self.stop:
                if not self.sem.acquire(timeout=0.2):
                    continue
                rid += 1
                k = random.choice("aaddr")
                self.kinds[rid] = k
                f = read_req(rid, self.oid) if k == "r" else deposit(rid, self.oid, 2 if k == "a" else 0)
                self.s.sendall(f)
                self.sent = rid
        except OSError as e:
            self.send_err = str(e)

    def reader(self):
        buf = b""
        try:
            while True:
                d = self.s.recv(65536)
                if not d:
                    self.end = "EOF"
                    return
                buf += d
                while len(buf) >= 48:
                    ln = struct.unpack_from("<I", buf)[0]
                    if len(buf) < ln:
                        break
                    _, _, fl, st = struct.unpack_from("<IBBH", buf)
                    rid = struct.unpack_from("<Q", buf, 16)[0]
                    self.answered[rid] = (st, fl)
                    buf = buf[ln:]
                    self.sem.release()
        except OSError as e:
            self.end = type(e).__name__


class Stuck:
    """A client that sends many requests and never reads (its answers fill both socket buffers)."""
    def __init__(self, port, oid):
        self.s = socket.create_connection(("127.0.0.1", port), 10)
        self.s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4096)
        self.s.setblocking(False)
        self.oid, self.n = oid, 0

    def pump(self):
        while True:
            try:
                self.s.send(read_req(self.n, self.oid) * 64)
                self.n += 64
            except BlockingIOError:
                time.sleep(0.01)
            except OSError:
                return


base = free_ports(SHARDS + 1)[0]
d = f"{work}/data"
args = ["--shards", str(SHARDS), "--port", str(base), "--data-dir", d, *auth.args]
p = start(args)
own = {}
for s in range(SHARDS):
    own[s] = [fc.create_here(base + s) for _ in range(NCL // SHARDS + 2)]
stopwait(p)
oids = {}
for s in range(SHARDS):
    for o in own[s]:
        oids[o] = s
bal0 = None
for run in range(RUNS):
    env = dict(os.environ)
    if SLOW != "none":
        env |= {"LD_PRELOAD": LIB, "DUET_SLOW": SLOW}
    p = start([*args, "--group-commit-us", GC], env)
    if bal0 is None:
        bal0 = {o: 1000000 for o in oids}
    clients = []
    for c in range(NCL):
        owner = c % SHARDS
        oid = own[owner][c // SHARDS]
        port = base + (owner if c % 2 == 0 else (owner + 1) % SHARDS)
        clients.append(Client(port, fc.oid_bytes(oid)))
        clients[-1].text = oid
    stuck = None
    if STUCK:
        stuck = Stuck(base + 1, fc.oid_bytes(own[1][-1]))
        threading.Thread(target=stuck.pump, daemon=True).start()
    ths = [threading.Thread(target=c.run, daemon=True) for c in clients]
    [t.start() for t in ths]
    time.sleep(random.uniform(0.3, 1.5))
    t0 = time.time()
    p.send_signal(SIG)
    if SECOND:
        time.sleep(random.uniform(0.0, 0.05))
        if p.poll() is None:
            p.send_signal(signal.SIGTERM)
    try:
        code = p.wait(30)
    except subprocess.TimeoutExpired:
        code = "HUNG>30s"
        p.kill()
        p.wait()
    dt = time.time() - t0
    for c in clients:
        c.stop = True
    time.sleep(0.5)
    if stuck:
        stuck.s.close()
    p2 = start(args)
    tot = dict(sent=0, answered=0, ran_unans=0, lost_acked=0, lost_durable=0, sent_after=0, notok=0)
    ends = {}
    for c in clients:
        st, bal = fc.balance(base, c.text)
        ran = bal - bal0[c.text]
        bal0[c.text] = bal
        deps = [r for r in range(1, c.sent + 1) if c.kinds.get(r) in "ad"]
        ran_set = set(deps[:ran])
        ans = c.answered
        tot["sent"] += c.sent
        tot["answered"] += len(ans)
        tot["notok"] += sum(1 for r in ans if ans[r][0] != 0)
        tot["ran_unans"] += sum(1 for r in ran_set if r not in ans)
        tot["lost_acked"] += sum(1 for r in deps if r in ans and ans[r][0] == 0 and r not in ran_set)
        tot["lost_durable"] += sum(1 for r in deps if r in ans and ans[r][0] == 0 and c.kinds[r] == "d"
                                   and r not in ran_set)
        if ran > len(deps):
            tot["ran_more_than_sent"] = 1
        ends[c.end] = ends.get(c.end, 0) + 1
    stopwait(p2)
    print(f"run {run}: exit {code} in {dt:.3f}s {tot} client ends {ends}", flush=True)
auth.stop()
print("WORK", work)
