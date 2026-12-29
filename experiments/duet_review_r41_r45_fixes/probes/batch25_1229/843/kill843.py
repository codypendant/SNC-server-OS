#!/usr/bin/env python3
"""Duet probe for PR 843: kill -9 the Rust server during paced checkpoints under heavy creates/updates/deletes,
then recover the directory with the Rust and the C++ server (each on its own copy) and check every acknowledged
account against the clients' record. Usage: kill843.py BUILD RS_SERVER WORK TRIALS SEED [killat.so]"""
import os, random, shutil, signal, socket, struct, subprocess, sys, threading, time, json

BUILD, RS, WORK, TRIALS, SEED = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4]), int(sys.argv[5])
KILLSO = sys.argv[6] if len(sys.argv) > 6 else None
EXEC, CREATE, DELETE = 1, 2, 3
TYPE_ID, OP_DEPOSIT, OP_WITHDRAW = 256, 1003, 1004


def free_port(n):
    while True:
        base = random.randint(20000, 60000)
        ok = True
        for p in range(base, base + n):
            s = socket.socket()
            try:
                s.bind(("127.0.0.1", p))
            except OSError:
                ok = False
            s.close()
        if ok:
            return base


def create_args(balance):
    a = bytearray(184)
    a[0:8] = struct.pack("<q", balance)
    a[8:16] = struct.pack("<Q", 1)
    a[16], a[17] = 3, 1
    a[24:27] = b"a@b"
    a[24 + 64:24 + 65] = b"n"
    return bytes(a)


def frame(kind, op, req, target, args):
    return struct.pack("<IBBHIIQ16sQ", 48 + len(args), kind, 0, 0, op, 0, req, target, 0) + args


def read_reply(c, buf):
    while len(buf) < 4 or len(buf) < struct.unpack_from("<I", buf)[0]:
        d = c.recv(1 << 16)
        if not d:
            raise ConnectionError
        buf += d
    n = struct.unpack_from("<I", buf)[0]
    h = bytes(buf[:n])
    del buf[:n]
    req = struct.unpack_from("<Q", h, 16)[0]
    status, app = struct.unpack_from("<HH", h, 6)
    tid = h[24:40]
    return req, status, app, tid


class Witness:
    def __init__(self):
        self.port = free_port(1)
        st = os.path.join(WORK, "witness.state")
        self.p = subprocess.Popen([f"{BUILD}/snc_witness", "--port", str(self.port), "--new-state", "1", "--state", st],
                                  stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        for _ in range(400):
            r = subprocess.run([f"{BUILD}/snc_ctl", "--control", f"127.0.0.1:{self.port}", "lease-authority"],
                               capture_output=True, text=True)
            if r.returncode == 0:
                self.id = r.stdout.strip()
                return
            time.sleep(0.05)
        raise SystemExit("no witness")


def start(binary, data, shards, flags, env=None, audit=None):
    port = free_port(shards + 1)
    args = [binary, "--shards", str(shards), "--port", str(port), "--leases", f"127.0.0.1:{W.port}",
            "--lease-authority", W.id, "--data-dir", data, "--admin-port", str(port + shards)]
    if audit:
        args += ["--audit-dir", audit]
    log = open(data + ".log", "ab")
    p = subprocess.Popen(args + flags, stdout=log, stderr=log, env=env)
    t0 = time.time()
    while True:
        try:
            s = socket.create_connection(("127.0.0.1", port + shards), timeout=1)
            s.close()
            break
        except OSError:
            if p.poll() is not None:
                return p, None
            if time.time() - t0 > 60:
                p.kill()
                return p, None
            time.sleep(0.05)
    return p, port


def admin(port, line):
    s = socket.create_connection(("127.0.0.1", port), timeout=30)
    s.sendall((line + "\n").encode())
    out = b""
    while True:
        d = s.recv(65536)
        if not d:
            break
        out += d
    return out.decode().strip()


def audit(binary, data, shards, tag):
    """Starts `binary` on its own copy, returns ({id: cents}, error)."""
    copy = f"{data}.{tag}"
    shutil.rmtree(copy, ignore_errors=True)
    shutil.copytree(data, copy, symlinks=True)
    adir = copy + ".audit"
    shutil.rmtree(adir, ignore_errors=True)
    os.makedirs(adir)
    p, port = start(binary, copy, shards, [], audit=adir)
    if port is None:
        p.wait()
        return None, open(copy + ".log", "rb").read()[-600:].decode(errors="replace")
    try:
        r = admin(port + shards, "AUDIT a")
        res = {}
        for line in open(os.path.join(adir, "a")):
            k, v = line.split()
            res[k] = int(v)
        return res, None if r.startswith("AUDIT") else r
    finally:
        p.send_signal(signal.SIGTERM)
        try:
            p.wait(20)
        except subprocess.TimeoutExpired:
            p.kill()
            p.wait()
        shutil.rmtree(copy, ignore_errors=True)
        shutil.rmtree(adir, ignore_errors=True)


def hexid(b):
    # Both engines print an ID as hi:lo? Normalized later by matching on both forms.
    hi, lo = struct.unpack("<QQ", b)
    return hi, lo


class Worker(threading.Thread):
    """One connection; its own accounts; pipelines up to `depth` operations on distinct accounts."""

    def __init__(self, port, rng, seedids, depth):
        super().__init__(daemon=True)
        self.port, self.rng, self.depth = port, rng, depth
        # id bytes -> acknowledged balance (None: acknowledged deleted)
        self.acked = dict(seedids)
        self.doubt = {}  # req -> (kind, id, value_if_applied)
        self.stop = False
        self.ops = 0

    def run(self):
        try:
            c = socket.create_connection(("127.0.0.1", self.port))
            c.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        except OSError:
            return
        buf = bytearray()
        req = 1
        rng = self.rng
        while not self.stop:
            live = [i for i, v in self.acked.items() if v is not None]
            batch, used = [], set()
            for _ in range(self.depth):
                r = rng.random()
                if r < 0.15 or not live:
                    bal = rng.randint(1, 10**6)
                    batch.append((req, CREATE, TYPE_ID, b"\0" * 16, create_args(bal), ("c", None, bal)))
                else:
                    i = rng.choice(live)
                    if i in used:
                        continue
                    used.add(i)
                    cur = self.acked[i]
                    if r < 0.30 and cur == 0:
                        batch.append((req, DELETE, 0, i, b"", ("d", i, None)))
                    elif r < 0.45 and cur > 0:
                        batch.append((req, EXEC, OP_WITHDRAW, i, struct.pack("<qQ", cur, 1), ("u", i, 0)))
                    else:
                        amt = rng.randint(1, 10**5)
                        batch.append((req, EXEC, OP_DEPOSIT, i, struct.pack("<qQ", amt, 1), ("u", i, cur + amt)))
                req += 1
            for b in batch:
                self.doubt[b[0]] = b[5]
            try:
                c.sendall(b"".join(frame(k, op, q, t, a) for q, k, op, t, a, _ in batch))
                for _ in batch:
                    q, st, app, tid = read_reply(c, buf)
                    kind, i, v = self.doubt.pop(q)
                    if st != 0:
                        if kind == "c":
                            raise SystemExit(f"create refused {st} {app}")
                        continue  # refused: nothing changed (e.g. a delete of a non-empty one)
                    if kind == "c":
                        self.acked[tid] = v
                    elif kind == "d":
                        self.acked[i] = None
                    else:
                        self.acked[i] = v
                    self.ops += 1
            except (ConnectionError, OSError):
                return


def idstr_forms(b):
    hi, lo = struct.unpack("<QQ", b)
    return b.hex()


def run_trial(t, rng):
    shards = rng.choice([1, 2, 4, 6])
    window = rng.choice([1, 1, 2, 4, 64])
    tokens = rng.choice([0, 1, 2])
    pacing = rng.choice(["on", "on", "off"])
    walk = rng.choice([1, 20, 100])  # us
    every = rng.choice([0.05, 0.1, 0.3])
    preload = rng.choice([3000, 12000, 25000])
    data = os.path.join(WORK, f"t{t}")
    shutil.rmtree(data, ignore_errors=True)
    flags = ["--checkpoint-s", str(every), "--ckpt-window", str(window), "--ckpt-sync-tokens", str(tokens),
             "--ckpt-pacing", pacing, "--ckpt-walk-min-us", str(walk), "--ckpt-walk-max-us", str(walk),
             "--ckpt-walk-ceiling-us", str(max(walk, 250)), "--ckpt-walk-batch", str(rng.choice([1, 16]))]
    env = dict(os.environ)
    mode = "time"
    if KILLSO and os.environ.get("DUET_SLOW_US"):
        env.update(LD_PRELOAD=KILLSO)  # slowed part writes: the window fills
    if KILLSO and rng.random() < 0.5:
        mode = f"{rng.choice(['write', 'sync', 'any'])}:{rng.choice(['pre', 'post'])}:{rng.randint(1, 40)}"
        kk, when, at = mode.split(":")
        env.update(LD_PRELOAD=KILLSO, DUET_KILL_AT=at, DUET_KILL_WHEN=when, DUET_KILL_KIND=kk)
    # Preload: one quick server without the kill library.
    p, port = start(RS, data, shards, ["--checkpoint-s", "0"])
    if port is None:
        return {"trial": t, "error": "preload start failed"}
    seeds = []
    for s in range(shards):
        c = socket.create_connection(("127.0.0.1", port + s))
        buf = bytearray()
        got = {}
        n = preload // shards
        for k in range(0, n, 512):
            m = min(512, n - k)
            c.sendall(b"".join(frame(CREATE, TYPE_ID, q + 1, b"\0" * 16, create_args(0)) for q in range(m)))
            for _ in range(m):
                q, st, app, tid = read_reply(c, buf)
                assert st == 0
                got[tid] = 0
        seeds.append(got)
        c.close()
    p.send_signal(signal.SIGTERM)
    p.wait()
    p, port = start(RS, data, shards, flags, env=env)
    if port is None:
        p.wait()
        return {"trial": t, "mode": mode, "error": "start failed",
                "log": open(data + ".log", "rb").read()[-300:].decode(errors="replace")}
    workers = [Worker(port + s, random.Random(rng.random()), seeds[s].items(), rng.choice([8, 64])) for s in range(shards)]
    for w in workers:
        w.start()
    deadline = time.time() + rng.uniform(0.3, 3.0)
    killed_by = "timer"
    while time.time() < deadline:
        if p.poll() is not None:
            killed_by = "preload-kill"
            break
        time.sleep(0.01)
    if p.poll() is None:
        p.send_signal(signal.SIGKILL)
    p.wait()
    for w in workers:
        w.stop = True
    for w in workers:
        w.join(10)
    # The model: acknowledged values, and in-doubt ones.
    must, may_extra = {}, 0
    doubt_map = {}
    for w in workers:
        for i, v in w.acked.items():
            must[i.hex()] = v
        for q, (kind, i, v) in w.doubt.items():
            if kind == "c":
                may_extra += 1
            else:
                doubt_map[i.hex()] = (kind, v)
    res = {"trial": t, "shards": shards, "window": window, "tokens": tokens, "pacing": pacing, "walk_us": walk,
           "every": every, "preload": preload, "mode": mode, "killed_by": killed_by,
           "ops": sum(w.ops for w in workers), "doubt": len(doubt_map) + may_extra}
    logtail = open(data + ".log", "rb").read()[-2000:].decode(errors="replace")
    res["duetkill"] = "DUETKILL" in logtail
    res["ckpts_seen"] = os.listdir(os.path.join(data, "ckpt")) if os.path.isdir(os.path.join(data, "ckpt")) else []
    views = {}
    for name, binary in (("rs", RS), ("cxx", f"{BUILD}/snc_server")):
        got, err = audit(binary, data, shards, name)
        if got is None:
            res[f"{name}_error"] = err
            continue
        views[name] = got
    problems = []
    for name, got in views.items():
        # Normalize IDs: map each engine's printed ID to our hex bytes by trying the forms.
        norm = {}
        for k, v in got.items():
            norm[k] = v
        idx = {}
        for k in must:
            b = bytes.fromhex(k)
            hi, lo = struct.unpack("<QQ", b)
            for form in (k, f"{hi:x}:{lo:x}", f"{hi}:{lo}", f"{hi:016x}{lo:016x}", f"{hi:016x}:{lo:016x}",
                         f"{lo:x}", f"{hi:016x}-{lo:016x}"):
                if form in norm:
                    idx[k] = form
                    break
        seen_forms = set()
        missing = wrong = resurrected = 0
        examples = []
        for k, v in must.items():
            f = idx.get(k)
            d = doubt_map.get(k)
            if f is not None:
                seen_forms.add(f)
            have = norm.get(f) if f is not None else None
            ok_vals = {v}
            if d:
                ok_vals.add(d[1])
            if have not in ok_vals:
                if v is None:
                    resurrected += 1
                elif have is None:
                    missing += 1
                else:
                    wrong += 1
                if len(examples) < 5:
                    examples.append((k, v, d, have))
        extra = len(set(norm) - seen_forms)
        if missing or wrong or resurrected or extra > may_extra:
            problems.append({"engine": name, "missing": missing, "wrong": wrong, "resurrected": resurrected,
                             "extra": extra, "may_extra": may_extra, "examples": examples,
                             "sample_key": next(iter(norm), None)})
    if "rs" in views and "cxx" in views and views["rs"] != views["cxx"]:
        problems.append({"engines_disagree": len(set(views["rs"].items()) ^ set(views["cxx"].items()))})
    res["accounts_checked"] = sum(1 for v in must.values() if v is not None)
    res["problems"] = problems
    if not problems and not any(k.endswith("_error") for k in res):
        shutil.rmtree(data, ignore_errors=True)
        for f in (data + ".log",):
            try:
                os.remove(f)
            except OSError:
                pass
    return res


if __name__ == "__main__":
    os.makedirs(WORK, exist_ok=True)
    random.seed(SEED)
    W = Witness()
    rng = random.Random(SEED)
    try:
        for t in range(TRIALS):
            r = run_trial(t, rng)
            print(json.dumps(r), flush=True)
    finally:
        W.p.kill()
