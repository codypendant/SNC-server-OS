#!/usr/bin/env python3
"""snc_ctl and snc_rs_ctl side by side: the same arguments, files and answers must give the same output and exit status,
the same requests in the same order, and the same files. Random UUIDs and the log's times are left out.

  arguments  good and bad command lines
  offline    witness-state, refound-state and high-water, on good, damaged and missing files
  durable    what a node may say of a record's durability
  driver     moves, aborts and backfills against witnesses and nodes played by this script, which now and then refuse,
             stay silent or say something odd. Its choices come from the seed, so both tools meet the same ones.

Usage: ctl_beside.py CXX_BUILD RS_CTL [SCENARIOS [FIRST_SEED]]   (from a seed above 1: only the driver)
"""
import fcntl
import os
import random
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor

BUILD, RS = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "tests"))
import test_async_failover as af  # noqa: E402
import test_refound_state as refound  # noqa: E402

AUTH = "00000000000000aa"
TOOLS = (f"{BUILD}/snc_ctl", RS)
SCENARIOS = int(sys.argv[3]) if len(sys.argv) > 3 else 400
FIRST = int(sys.argv[4]) if len(sys.argv) > 4 else 1
WORK = tempfile.mkdtemp(prefix="snc-ctl-")


def masked(text):
    text = re.sub(r"\[ *\d+\.\d{3}\]", "[T]", text)
    return re.sub(r"\b[0-9a-f]{32}\b", "UUID", text)


def run(tool, args, timeout=150):
    r = subprocess.run([tool, *args], capture_output=True, text=True, errors="replace", timeout=timeout)
    return r.returncode, masked(r.stdout), masked(r.stderr)


class Fake:
    """Three witnesses and four nodes (two groups of two)."""

    def __init__(self):
        self.lock, self.log, self.answer = threading.Lock(), [], lambda who, line: None
        self.ports = []
        for who in range(7):
            s = socket.create_server(("127.0.0.1", 0), backlog=64)
            self.ports.append(s.getsockname()[1])
            threading.Thread(target=self.serve, args=(who, s), daemon=True).start()
        self.control = ",".join(f"127.0.0.1:{p}" for p in self.ports[:3])
        self.nodes = ",".join(f"{i + 1}@127.0.0.1:{p}" for i, p in enumerate(self.ports[3:]))

    def serve(self, who, s):
        while True:
            c = s.accept()[0]
            with c, c.makefile("rb") as f:
                line = f.readline().decode().rstrip("\n")
                with self.lock:
                    self.log.append((who, line))
                    said = self.answer(who, line)
                if said is not None:
                    c.sendall(said.encode() + b"\n")


ID = "0000000100000000-0000000000000%03x"
ODD = ["", "NO", "NO bad request", "OK", "what", "STATE", "STATE x y", "STATE 5", "MAP", "INFO 1 2", "HAVE", "HAVE 2 a:b",
       "HAVE 1 a:b:c", "OBJS 1 2 3", "OBJS 0 0 authority=bb 0", "ROLE", "ROLE s 1 aa", "ROLE f 1 aa", "ROLE m 1 aa", "ROLE p 1 bb", "ROLE p 1 0",
       "NO E_LINEAGE", "NO E_VERSION_CONFLICT 2 0", "NO E_OVERLOADED 2 0", "NO E_STALE", "STATES x", "STATES 2 1:1:0:5:1:1"]


class Play:
    """A cluster that does what it is asked, except where the seed says otherwise. After `trouble` requests it only does
    what it is asked."""

    def __init__(self, seed, first_map):
        self.r = random.Random(seed)
        self.version, self.map = self.r.randint(1, 9), first_map
        self.rate, self.trouble = self.r.choice([0, 0.05, 0.2, 0.5]), self.r.randint(10, 60)
        self.serving, self.phase = {}, {}
        self.objects = self.r.choice([0, 1, 2, 7, 8, 9, 30])
        self.conflicts, self.missing = self.r.random() < 0.1, self.r.random() < 0.1
        self.held = self.r.random() < 0.1  # the source serves what it sealed
        self.unsealed = self.r.random() < 0.05

    def object(self, i, payload):
        return f"{ID % i}:{i + 1}:1:1:{i * 77}:{payload}"

    def __call__(self, who, line):
        self.trouble -= 1
        if self.trouble > 0 and self.r.random() < self.rate:
            kind = self.r.random()
            if kind < 0.4:
                return None
            if "MOVE STAGE" not in line or kind < 0.9:
                odd = self.r.choice(ODD)
                return odd if "E_OVERLOADED" not in odd or self.r.random() < 0.3 else "NO"
        w = line.split()
        if line == "PLACEMENT SYNC":
            return f"STATE {self.version} {self.map}"
        if line.startswith("PLACEMENT CAS "):
            at, text = line.split(" ", 3)[2:]
            if int(at) != self.version or self.r.random() < self.rate / 4:
                return f"NO version {self.version}"
            self.version, self.map = self.version + 1, text
            return "OK" if self.r.random() >= self.rate / 4 else None  # done, but its answer is lost
        group, what = (who - 3) // 2, w[1]
        if what == "ROLE":
            return ("ROLE p 4 aa", "ROLE s 4 aa")[(who - 3) % 2]
        if what == "INFO":
            phase, by = self.phase.get(group, (1, "0"))
            return f"INFO {phase} 1 {by} 2 1 1 1 {int(self.held and phase == 2)} 0 1 0 0 flags=0 proof=none arrived=0:0"
        if what == "HAVE":
            n = self.r.randint(0, self.objects)
            return " ".join([f"HAVE {n}", *(self.object(i, self.r.choice(["-", "~", "abcd"])) for i in range(n))])
        if what == "EXPORT":
            n = self.objects
            return " ".join([f"OBJS {n} 99 authority=aa {n}",
                             *(self.object(i, self.r.choice(["-", "~", "0102ff"])) for i in range(n))])
        if what == "SEAL":
            self.phase[group] = (2, w[3]) if not self.unsealed else (1, "0")
            return "OK 2 1 rest"
        if what == "STAGE":
            final = w[7] == "1"
            if final and self.conflicts:
                return "NO E_VERSION_CONFLICT 2 1"
            if final and self.r.random() < 0.5:
                self.phase[group] = (3, w[3])
            return "OK 3 1 rest"
        if what == "ACTIVATE" and self.missing:
            return "NO 4 1 2 proof=missing x"
        if what == "STATES":
            n = self.r.randint(0, 12)
            one = lambda: (f"{self.r.randint(0, 14)}:{self.r.choice([1, 1, 1, 2, 3])}:{self.r.choice([0, 0, 0, 1])}:"
                           f"{self.r.randint(0, 4):x}:{self.r.choice([0, 1, 1, 1, 9])}:{self.r.choice([1] * 30 + [0] * 9 + ['00', 'x', ''])}")
            return " ".join([f"STATES {n}", *(one() for _ in range(n))])
        return "OK 1"


def scenario(seed):
    """One seed's arguments and answers, for both tools. Returns what the two said."""
    r, fake = random.Random(f"args {seed}"), Fake()
    kept = []
    fake.answer = lambda who, line: kept.append(line) or "OK"
    groups = "1:1/1/2+2/1/2,1:3/1/2+4/1/2"
    v2 = ["--placement-v2"] if r.random() < 0.3 else []
    assert run(TOOLS[0], ["--control", fake.control, *v2, "init", "--nodes", fake.nodes, "--groups", groups])[0] == 0
    first = kept[0].split(" ", 2)[2]
    slot, to = r.choice([0, 5, 2047, 2048, 4095]), r.choice([0, 1, 1, 1, 2])
    steps = ["prepared", "copying", "copied", "sealed", "staged", "committed", "activated", "aborted"]
    knobs = [x for k, v in (("--stop-after", r.choice(steps)), ("--chunk", str(r.choice([0, 1, 3, 100]))))
             if r.random() < 0.3 for x in (k, v)]
    move = ["move", *knobs, str(slot), str(to)]
    plans = [[move], [move, ["move", str(slot), str(to)]], [move, ["move", *knobs[:2], "--abort", str(slot)]],
             [["placement", "backfill"]], [move, ["move", str(r.randrange(4096)), "1"], ["placement", "backfill"]]]
    plan = r.choice(plans)
    both = []
    for tool in TOOLS:
        play = Play(seed, first)
        fake.log, fake.answer = [], play
        flags = ["--placement-v2"] if v2 or any("backfill" in a for a in plan) else []
        said = [run(tool, ["--control", fake.control, *flags, *a]) for a in plan]
        # The next one's first answer must not race with the last one's request.
        both.append((said, fake.log, play.version, play.map))
    return seed, plan, both


def durable():
    """Only a record that its owner calls durable is an arrival, and a word that is no number calls it nothing."""
    fake, kept = Fake(), []
    fake.answer = lambda who, line: kept.append(line) or "OK"
    run(TOOLS[0], ["--control", fake.control, "init", "--nodes", fake.nodes, "--groups", "1:1/1/2+2/1/2,1:3/1/2+4/1/2"])
    bad, words = 0, ("1", "01", "0", "00", "x", "", "-", "true")
    for word in words:
        both = []
        for tool in TOOLS:
            play = Play(0, kept[0].split(" ", 2)[2])
            play.trouble = 0
            states = lambda who: f"STATES 1 7:1:0:5:1:{word}" if who < 5 else "STATES 0"
            fake.log = []
            fake.answer = lambda who, line: states(who) if line == "MOVE STATES" else play(who, line)
            said = run(tool, ["--control", fake.control, "--placement-v2", "placement", "backfill"])
            both.append((said, fake.log, play.map))
        bad += differ(f"durable {word!r}", both)
        changed = any("PLACEMENT CAS" in line for _, line in both[1][1])
        if changed != (word in ("1", "01")):
            bad += 1
            print(f"durable {word!r}: {'a' if changed else 'no'} change of the placement: {both[1][0]}")
    return bad, len(words)


def arguments():
    fake = Fake()
    fake.answer = lambda who, line: {"PLACEMENT GET": "NONE", "LEASES ID": "ID 00000000000000aa"}.get(line, "OK")
    c, n, g = ["--control", fake.control], ["--nodes", "1@127.0.0.1:5"], ["--groups", "1:1/2/3"]
    lines = [[], ["get"], ["--control"], ["--control", ""], [*c], [*c, "get"], [*c, "get", "junk"], ["junk", *c, "get"],
             ["get", *c], [*c, "lease-authority"], [*c, "placement"], [*c, "placement", "x"], [*c, "placement", "backfill"],
             [*c, "--tls-dir", "/nonexistent", "get"], [*c, "--cluster-name", "x", "get"],
             [*c, "--tls-dir", "/nonexistent", "--cluster-name", "x", "get"], ["--control", "127.0.0.1:1", "get"],
             ["--control", "127.0.0.1:1", "lease-authority"], ["--control", "127.0.0.1:1", "init", *n, *g],
             ["--control", "a@127.0.0.1:1,a@127.0.0.1:2", "get"], ["--control", "10.0.0.1:1", "get"],
             ["--control", "nohost.invalid:1", "get"], ["--help"], ["get", "--help"],
             [*c, "move"], [*c, "move", "1"], [*c, "move", "4096", "1"], [*c, "move", "1", "65536"], [*c, "move", "+1", "1"],
             [*c, "move", "--abort", "x"], [*c, "move", "--abort", "4096"], [*c, "move", "--chunk", "1"],
             [*c, "move", "--stop-after", "sealed", "1"], [*c, "move", "1", "1", "1"], [*c, "move", "-1", "0"],
             [*c, "move", "", ""], [*c, "move", "1", " 1"]]
    for list_ in ("x", ":1", "127.0.0.1:", "127.0.0.1:0", "127.0.0.1:65536", "127.0.0.1:1,", ",127.0.0.1:1",
                  "127.0.0.1:+1", "@127.0.0.1:1", "a b@127.0.0.1:1", "127.0.0.1", "127.0.0.1:000001"):
        lines.append(["--control", list_, "get"])
    for nodes in ("", "1@127.0.0.1:5,", "1", "@h:1", "x@127.0.0.1:5", "4294967296@127.0.0.1:5", "1@127.0.0.1:0", "1@:5",
                  "1@127.0.0.1:65536", "1@127.0.0.1:5,1@127.0.0.1:6", ",1@127.0.0.1:5", "1@a b:5", "2@127.0.0.1:5",
                  "1@127.0.0.1:5,2@127.0.0.1:6", "1@h@i:5", "1@10.0.0.1:5"):
        lines.append([*c, "init", "--nodes", nodes, *g])
    for groups in ("", "1:1/2/3,", "1", "0:1/2/3", "1:", ":1/2/3", "65536:1/2/3", "65535:1/2/3", "1:1/2", "1:1/2/",
                   "1:1/2/3/", "1:1/2/3/4", "1:1/2/3+", "1:+1/2/3", "1:1/2/3++1/2/3", "1:1/2/3+1/2/3", "1:9/2/3", "x:1/2/3",
                   "1:x/2/3", "1:1/65536/3", "1:1/2/65536", "1:1/2/3,1:1/4/5", "3:1/2/3,2:1/4/5,1:1/6/7", "1:1//3",
                   ",".join(["1:1/2/3"] * 256), ",".join(["1:1/2/3"] * 257), "1:1/0/0"):
        lines.append([*c, "init", *n, "--groups", groups])
        lines.append([*c, "--placement-v2", "init", *n, "--groups", groups])
    bad = 0
    for args in lines:
        both = []
        for tool in TOOLS:
            fake.log = []
            both.append((run(tool, args), [(who, masked(line)) for who, line in fake.log]))
        bad += differ(f"arguments {' '.join(args)[:200]}", both)
    fake.log = []
    for chunk in ("5x", "x", "", "-1", "+1", "2147483648"):  # C++ takes what it can read of it
        rc, _, said = run(RS, [*c, "move", "--chunk", chunk, "1", "1"])
        if rc != 2 or "usage" not in said or fake.log:
            bad += 1
            print(f"--chunk {chunk!r}: exit {rc}, {len(fake.log)} requests, {said[:200]}")
    return bad, len(lines) + 6


def offline():
    """State files as a witness writes them, and worse; a server's directory, and worse."""
    bad = count = 0
    d = f"{WORK}/files"
    os.makedirs(d)
    w, dirs = real_files()
    texts = {"real": w, "empty": "", "junk": "junk\n", "cut": w[:-1], "cut2": w[:len(w) // 2], "twice": w + w}
    for i, (old, new) in enumerate([("next", "nxet"), (" id ", " di "), (" by ", " yb "), ("next 4", "next x4"),
                                    ("next ", "next 9999999999999999999999"), ("next ", "next 7205759403792793")]):
        assert old in w, (old, w)
        texts[f"edit{i}"] = w.replace(old, new)
    texts.update(crafted_states())
    for name, text in texts.items():
        open(f"{d}/{name}", "w").write(text)
    good = {"--new": "ab", "--floor": str(1 << 33), "--version": "99"}
    changes = [{}, {"--new": "random"}, {"--from": "0"}, {"--from": "1"}, {"--from": "0", "--lineage": "0"},
               {"--lineage": "0"}, {"--lineage": "7"}, {"--new": "0"}, {"--new": AUTH}, {"--new": "xyz"},
               {"--new": "1" * 17}, {"--floor": "1"}, {"--floor": str(1 << 32)}, {"--floor": str((1 << 33) - 1)}, {"--floor": "-1"}, {"--floor": "+5000000000"},
               {"--floor": str(1 << 56)}, {"--floor": str((1 << 56) - 1)}, {"--floor": str((1 << 56) - (1 << 32) - 1)},
               {"--floor": str((1 << 56) - (1 << 32))}, {"--version": "0"}, {"--version": "1"}, {"--version": "2"},
               {"--version": "3"}, {"--version": str(1 << 63)}, {"--version": str((1 << 63) - 1)},
               {"--version": str(1 << 64)}, {"--version": "18446744073709551615"}, {"--from": None}, {"--new": None}]
    jobs = [["witness-state"], ["witness-state", "a", "b"], ["high-water"], ["refound-state"], ["refound-state", "a", "b"],
            ["witness-state", f"{d}/missing"], ["witness-state", d], ["high-water", f"{d}/real"], ["high-water", d],
            ["high-water", "/nonexistent"]]
    jobs += [["witness-state", f"{d}/{name}"] for name in texts]
    for name in texts:
        ident = re.search(r" id ([0-9a-f]{16}) ", text)
        old = ident[1] if ident else AUTH
        good |= {"--from": old, "--lineage": old}
        for change in changes if name in ("real", "zero", "accepted", "open", "none", "first") else changes[:3]:
            flags = [x for k, v in {**good, **change}.items() if v is not None for x in (k, v)]
            jobs.append(["refound-state", f"{d}/{name}", "OUT", *flags])
    flags = [x for kv in good.items() for x in kv]
    jobs += [["refound-state", f"{d}/real", f"{d}/empty", *flags], ["refound-state", f"{d}/real", "/nonexistent/x", *flags],
             ["refound-state", f"{d}/missing", "OUT", *flags], ["refound-state", f"{d}/real", "OUT", *flags[:-2], "--new", "1"],
             ["refound-state", f"{d}/real", "OUT", *flags, "x"]]
    for args in jobs:
        both = []
        for tool in TOOLS:
            out = f"{WORK}/out"
            said = run(tool, [out if a == "OUT" else a for a in args])
            made = open(out, "rb").read() if os.path.exists(out) else None
            left = sorted(f for f in os.listdir(WORK) if f.startswith("out"))
            for f in left:
                os.unlink(f"{WORK}/{f}")
            if "random" in args and made:
                made = re.sub(rb"id [0-9a-f]{16} by refound", b"", made)
                said = (said[0], re.sub(r"(new|sha256)=\w+", "", said[1]), said[2])
            both.append((re.sub(r"\.new\.\d+", ".new.PID", repr(said)), made, left))
        bad, count = bad + differ(f"offline {' '.join(args)}", both), count + 1
    for name, path in dirs.items():
        held = "running" in name
        lock = os.open(path, os.O_RDONLY) if held else None
        if held:
            fcntl.flock(lock, fcntl.LOCK_EX)
        both = [run(tool, ["high-water", path]) for tool in TOOLS]
        if both[0][0] == -6:  # damage ends the C++ tool by abort(); the words are the same
            why = re.search(r"(?:what\(\):  |snc storage: )(.*?)(?: \(errno \d+\))?\n", both[0][2])[1]
            both[0] = (1, "", f"snc_ctl: {why}\n")
        if held:
            os.close(lock)
        bad, count = bad + differ(f"high-water {name}", both), count + 1
    return bad, count


def crafted_states():
    """Leases as no short run leaves them: accepted only, from before the authority had an ID, near the limits."""
    top = (1 << 56) - 1
    good, late = f"next 4294967296 id {AUTH} by a", f"next 8589934592 id {AUTH} by b"
    leases = {  # the chosen value, the open instance, its promise, the accepted ballot and value
        "zero": ("3 next 4294967296 by a", 4, 0, "0 0 "), "accepted": (f"3 {good}", 4, 7, f"7 4 {late}"),
        "open": (f"3 {good}", 9, 0, "0 0 "), "none": ("0 ", 1, 0, "0 0 "), "first": ("0 ", 1, 7, f"7 1 {late}"),
        "badaccepted": (f"3 {good}", 4, 7, "7 4 next x by b"), "full": (f"3 next {top} id {AUTH} by a", 4, 0, "0 0 "),
        "over": (f"3 next {top + 1} id {AUTH} by a", 4, 0, "0 0 "), "shortid": ("3 next 4294967296 id aa by a", 4, 0, "0 0 "),
        "upper": (f"3 next 4294967296 id {AUTH.upper()} by a", 4, 0, "0 0 "), "byid": ("3 next 4294967296 id by", 4, 0, "0 0 "),
        "spaces": (f"3  next  4294967296  id  {AUTH}  by  a ", 4, 0, "0 0 "), "longby": (f"3 {good} b", 4, 0, "0 0 "),
        "nearv": (f"{(1 << 63) - 2} {good}", (1 << 63) - 1, 0, "0 0 ")}
    texts = {k: f"chosen leases {c}\nopen leases {o}\npromised leases {p}\naccepted leases {a}\n"
             for k, (c, o, p, a) in leases.items()}
    texts["other"] = texts["open"] + "chosen ha/0 5 term 3 x\nopen ha/0 6\npromised ha/0 8\naccepted ha/0 8 6 term 4 y\n"
    texts["legacy"] = "chosen 5 term 3 x\nopen 6\npromised 8\naccepted 8 6 term 4 y\n"
    texts["mixed"] = texts["open"] + "open 6\n"
    return texts


def real_files():
    """What a witness and a node leave: the state file's text, and directories as they are and damaged."""
    work = f"{WORK}/real"
    os.mkdir(work)
    w, dirs = refound.Witnesses(work), {}
    try:
        for i in range(3):
            w.start(i)
        ident = w.ident_of(0)
        for name, more in (("log", []), ("checkpoint", ["--checkpoint-s", "1"])):
            d, (port, admin) = f"{WORK}/{name}", af.free_ports(2)
            p = af.Proc([f"{BUILD}/snc_server", "--data-dir", d, "--port", str(port), "--admin-port", str(admin), "--shards",
                         "2", "--objects", "1000", "--leases", w.peers, "--lease-authority", ident, *more])
            assert af.wait_port(port) and af.wait_port(admin), p.text()
            refound.acked(port, 20)
            if more:
                while not any(files for _, _, files in os.walk(f"{d}/ckpt")):
                    time.sleep(0.1)
                time.sleep(1)
                refound.acked(port, 5)
            dirs[f"{name}, running"] = d
            p.stop()
            dirs[name] = d
        text = open(w.state(0)).read()
    finally:
        w.close()
    rng = random.Random(FIRST)
    for name in ("log", "checkpoint"):
        for root, _, files in os.walk(dirs[name]):
            for f in files:
                for how in ("gone", "empty", "cut", "flipped", "flipped late"):
                    part = os.path.relpath(os.path.join(root, f), dirs[name])
                    d = f"{WORK}/d{len(dirs)}"
                    shutil.copytree(dirs[name], d, copy_function=os.link)
                    at = f"{d}/{part}"
                    data = bytearray(open(at, "rb").read())
                    os.unlink(at)
                    if how == "gone":
                        pass
                    elif data and how != "empty":
                        used = len(bytes(data).rstrip(b"\0")) or 1
                        i = rng.randrange(used // 2 if how == "flipped late" else 0, used)
                        data[i] ^= 1 << rng.randrange(8)
                        open(at, "wb").write(data[:i] if how == "cut" else data)
                    else:
                        open(at, "wb").close()
                    dirs[f"{name}, {part} {how}"] = d
    d = f"{WORK}/junk-authority"
    shutil.copytree(dirs["log"], d, copy_function=os.link)
    open(f"{d}/lease_authority", "wb").write(b"junk")
    os.mkdir(f"{WORK}/empty")
    dirs |= {"junk authority": d, "empty": f"{WORK}/empty"}
    return text, dirs


def differ(what, both):
    if both[0] == both[1]:
        return 0
    print(f"DIFFER {what}\n  C++  {both[0]}\n  Rust {both[1]}"[:6000])
    return 1


def main():
    try:
        bad = 0
        for name, part in (("arguments", arguments), ("offline", offline), ("durable", durable)) if FIRST == 1 else ():
            b, n = part()
            print(f"{name}: {n} calls, {b} differ", flush=True)
            bad += b
        b, ends = 0, {}
        with ThreadPoolExecutor(24) as pool:
            for seed, plan, both in pool.map(scenario, range(FIRST, FIRST + SCENARIOS)):
                b += differ(f"driver seed {seed} {plan}", both)
                for _, out, _ in both[0][0]:
                    k = re.sub(r"[0-9a-f]{16}|\d+", "N", out.strip())[:60]
                    ends[k] = ends.get(k, 0) + 1
        for k, n in sorted(ends.items(), key=lambda e: -e[1]):
            print(f"  {n:4} {k}")
        print(f"driver: {SCENARIOS} scenarios, {b} differ")
        sys.exit(1 if bad + b else 0)
    finally:
        shutil.rmtree(WORK)


if __name__ == "__main__":
    main()
