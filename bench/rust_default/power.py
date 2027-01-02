#!/usr/bin/env python3
"""Gate 6 of docs/RUST_DEFAULT_PLAN.md: the power goes while writes are under way, and every operation is compared with the
clients' log before anything else writes.

  power.py run MACHINE OUT --engine rust --cuts 10 [--seed N]
  power.py judge OUT

It runs on a second machine, with the clients, their logs and the witness that hands out object IDs. The machine that loses
its power runs one server without a second copy. MACHINE is a JSON file that says how to reach it:

  shell     words before a command that runs there: ["ssh", "r640"], or ["sh", "-c"] for a trial on one machine
  link      a command here that makes the ports below reachable, both ways, while it runs; null on one machine
  ports     {"client": the first shard's, "admin": ..., "witness": ...}, the same numbers on both machines
  cut       a command here that cuts the power; null: it asks for the plug to be pulled, and waits until the machine is gone
  up        a command here that brings the machine back, its disk mounted
  count     a command there that prints the drive's own count of unexpected power losses; null if it has none
  dir       a directory there, on the disk under test, not yet there
  programs  {"cxx": ..., "rust": ...}: there, a directory with snc_server or snc_rs_server
  witness   {"cxx": ..., "rust": ...}: here, the same for the witness and snc_ctl
  shards, workers

A cut counts if that count went up, and if operations were under way. OUT/ENGINE keeps the clients' logs of all cuts, one
checker (tests/switch/check.py) judges them after each, and the same directory goes on to the next cut. OUT/cuts.jsonl has
a line for every cut. A server that does not start again is a loss."""
import argparse
import json
import os
import random
import signal
import subprocess
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
SWITCH = os.path.join(HERE, "..", "..", "tests", "switch")
sys.path.insert(0, SWITCH)
import load  # noqa: E402

NEED = {"rust": 10, "cxx": 5}


def wait(cond, what, timeout=900, every=0.2):
    end = time.time() + timeout
    while not (v := cond()):
        if time.time() > end:
            raise AssertionError(f"timed out after {timeout} s: {what}")
        time.sleep(every)
    return v


class Node:
    def __init__(self, machine, out, engine):
        self.m, self.engine, self.out = machine, engine, os.path.join(out, engine)
        self.logs, self.config, self.linked, self.witness = f"{self.out}/logs", f"{self.out}/config.json", None, None
        os.makedirs(self.logs, exist_ok=True)
        self.name = "snc_rs" if engine == "rust" else "snc"
        self.dir = f"{machine['dir']}/{engine}"

    def there(self, command, timeout=60, check=True):
        r = subprocess.run([*self.m["shell"], command], capture_output=True, text=True, timeout=timeout, stdin=subprocess.DEVNULL)
        assert not check or r.returncode == 0, (command, r.returncode, r.stdout, r.stderr)
        return r.stdout.strip() if r.returncode == 0 else None

    def alive(self):
        try:
            return self.there("echo on", 10, False) == "on"
        except subprocess.TimeoutExpired:
            return False

    def count(self):
        return int(self.there(self.m["count"])) if self.m["count"] else None

    def begin(self):
        """The link and the witness, which both stay on this side."""
        p, at, b = self.m["ports"], f"127.0.0.1:{self.m['ports']['witness']}", self.m["witness"][self.engine]
        if self.witness is None:
            state = f"{self.out}/witness.state"
            self.witness = subprocess.Popen(
                [f"{b}/{self.name}_witness", "--port", str(p["witness"]), "--state", state, "--id", "0", "--peers", at,
                 *([] if os.path.exists(state) else ["--new-state", "1"])],
                stdout=open(f"{self.out}/witness.log", "a"), stderr=subprocess.STDOUT)
            ask = [f"{b}/{self.name}_ctl", "--control", at, "lease-authority"]
            self.authority = wait(lambda: subprocess.run(ask, capture_output=True, text=True).stdout.strip(), "the witness", 20)
        if self.m["link"] and (self.linked is None or self.linked.poll() is not None):
            self.linked = subprocess.Popen(["sh", "-c", f"exec {self.m['link']}"])

    def start(self):
        """Starts the server there and waits until it serves. Returns why it does not, or None."""
        p = self.m["ports"]
        args = [f"{self.m['programs'][self.engine]}/{self.name}_server", "--shards", self.m["shards"], "--data-dir",
                f"{self.dir}/data", "--port", p["client"], "--admin-port", p["admin"], "--checkpoint-s", 5,
                "--leases", f"127.0.0.1:{p['witness']}", "--lease-authority", self.authority]
        log = f"{self.dir}/server.log"
        self.there(f"mkdir -p {self.dir} && {{ setsid {' '.join(map(str, args))} >> {log} 2>&1 < /dev/null & "
                   f"echo $! > {self.dir}/pid; }}")
        end = time.time() + 300
        while time.time() < end:
            try:
                c = load.Admin(load.Net({"certs": None}), p["admin"])
                if " blocked=0" in c.ask("STATUS"):
                    return None
            except (OSError, load.Lost):
                pass
            if self.there(f"kill -0 $(cat {self.dir}/pid)", check=False) is None:
                return "it ended: " + self.there(f"tail -c 600 {log}")
            time.sleep(0.05)
        return "it does not serve after 300 s"

    def stop(self):
        self.there(f"kill $(cat {self.dir}/pid) && while kill -0 $(cat {self.dir}/pid) 2>/dev/null; do sleep 0.1; done",
                   check=False)

    def close(self):
        for p in (self.linked, self.witness):
            if p and p.poll() is None:
                p.terminate()
                p.wait()

    # ---- the clients ----

    def accounts(self, each=4):
        net, shards = load.Net({"certs": None}), self.m["shards"]
        ports = [load.Port(net, self.m["ports"]["client"] + s) for s in range(shards)]
        args = load.struct.pack("<qQBB6s64s96s", 1 << 40, 1, 1, 1, b"", b"e", b"n")
        made = []
        for i in range(self.m["workers"] * each):
            said = ports[i % shards].call(load.CREATE, load.ACCOUNT, load.NOBODY, args)
            assert said[0] == "OK", said
            made.append(said[3])
        node = {"id": 1, "client": self.m["ports"]["client"], "admin": self.m["ports"]["admin"]}
        with open(self.config, "w") as f:
            json.dump({"certs": None, "seed": random.random(), "logs": self.logs, "shards": shards, "groups": [[node]],
                       "owner": {load.slot_of(a): 0 for a in made},
                       "accounts": [[a.hex() for a in made[i * each:(i + 1) * each]] for i in range(self.m["workers"])]}, f)

    def work(self):
        out = open(f"{self.out}/clients.log", "a")
        return [subprocess.Popen([sys.executable, f"{SWITCH}/load.py", self.config, "work", str(n)], stdout=out, stderr=out)
                for n in range(self.m["workers"])]

    def read_all(self):
        """Every account, once nothing changes: credits of transfers arrive after a start. Nothing else writes."""
        config = json.load(open(self.config))
        readers = [load.Worker(config, n) for n in range(self.m["workers"])]
        failed = []

        def settle(w):
            try:
                w.total, w.doubt = 0, True
                w.settle()
            except Exception as e:  # noqa: BLE001
                failed.append(repr(e))
        threads = [threading.Thread(target=settle, args=(w,)) for w in readers]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
        return failed

    def check(self):
        logs = [f"{self.logs}/{f}" for f in sorted(os.listdir(self.logs))]
        r = subprocess.run([sys.executable, f"{SWITCH}/check.py", *logs], capture_output=True, text=True)
        return {0: "passed", 1: "failed"}.get(r.returncode, "not decided"), r.stdout[-1500:] + r.stderr[-1500:]

    def under_way(self, began):
        """Operations that were sent, and not answered when the clients were stopped; and those answered since `began`."""
        sent, said = set(), 0
        for name in os.listdir(self.logs):
            for t, e in check_lines(f"{self.logs}/{name}"):
                if t < began or e[0] not in ("send", "said"):
                    continue
                if e[0] == "send":
                    sent.add(e[2])
                else:
                    sent.discard(e[3])
                    said += 1
        return len(sent), said


def check_lines(path):
    import check
    return check.lines(path)


def one(node, r):
    """One cut, from a server that serves to one that was judged."""
    m, said = node.m, {"engine": node.engine, "at": time.strftime("%FT%TZ", time.gmtime())}
    before, began = node.count(), load.now()
    clients = node.work()
    said["after_s"] = round(r.uniform(3, 10), 2)
    time.sleep(said["after_s"])
    assert all(p.poll() is None for p in clients), open(f"{node.out}/clients.log").read()[-2000:]
    if m["cut"]:
        subprocess.run(m["cut"], shell=True, check=True)
    else:
        print("PULL THE PLUG NOW, and plug it in again after ten seconds", flush=True)
    wait(lambda: not node.alive(), "the machine is gone", every=0.5)
    for p in clients:
        p.send_signal(signal.SIGKILL)
        p.wait()
    said["under_way"], said["answered"] = node.under_way(began)
    if m["up"]:
        subprocess.run(m["up"], shell=True, check=True)
    wait(node.alive, "the machine is back", every=1)
    after = node.count()
    said["counted"] = [before, after]
    node.begin()
    if why := node.start():
        return {**said, "verdict": "failed", "why": why}
    if why := node.read_all():
        return {**said, "verdict": "not decided", "why": why}
    said["verdict"], said["check"] = node.check()
    if said["verdict"] == "passed":
        if before is not None and after <= before:
            said.update(verdict="not decided", why="the drive saw no power loss")
        elif not said["under_way"] or not said["answered"]:
            said.update(verdict="not decided", why="nothing was under way")
    return said


def judge(cuts):
    """Of all cuts: a loss fails; what did not count is missing."""
    passed = {e: sum(c["engine"] == e and c["verdict"] == "passed" for c in cuts) for e in NEED}
    if any(c["verdict"] == "failed" for c in cuts):
        return passed, "failed"
    return passed, "passed" if all(passed[e] >= NEED[e] for e in NEED) else "not decided"


def main():
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="do", required=True)
    p = sub.add_parser("run")
    p.add_argument("machine")
    p.add_argument("out")
    p.add_argument("--engine", choices=sorted(NEED), required=True)
    p.add_argument("--cuts", type=int, required=True)
    p.add_argument("--seed", type=int, default=1)
    sub.add_parser("judge").add_argument("out")
    a = ap.parse_args()
    path = f"{a.out}/cuts.jsonl"
    if a.do == "run":
        node, r = Node(json.load(open(a.machine)), a.out, a.engine), random.Random(f"power {a.seed}")
        try:
            fresh = not os.path.exists(node.config)
            node.begin()
            if why := node.start():
                sys.exit(f"the first start: {why}")
            if fresh:
                node.accounts()
            for _ in range(a.cuts):
                said = one(node, r)
                with open(path, "a") as f:
                    f.write(json.dumps(said) + "\n")
                print(json.dumps(said), flush=True)
                if said["verdict"] == "failed":
                    break  # what is there is evidence
            else:
                node.stop()
        finally:
            node.close()
    cuts = [json.loads(x) for x in open(path)]
    passed, said = judge(cuts)
    print(f"GATE 6: {said}; cuts that count: {passed}, needed: {NEED}")


if __name__ == "__main__":
    main()
