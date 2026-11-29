import base64
import json
import pickle
import os
import shutil
import signal
import subprocess
import sys
import threading
import time
import urllib.request
from datetime import datetime
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import psycopg

from tracka import jlog
from tracka.run import HERE, Run

HC6 = Path(__file__).resolve().parent
BUILD = HC6 / "build"
RUNS = Path("/tmp/tracka-hc6-runs")
CARGO = "/tmp/tracka-hc6-cargo"
OUT = HC6 / "results" / "hc6.jsonl"
ARMS = [
    "dbos",
    "dbos-s2r",
    "restate",
    "restate-s2r",
    "temporal",
    "temporal-s2",
    "langgraph",
    "langgraph-s2r",
]
MUT = "langgraph-mut"
DECODE = """
import json, sys
from temporalio.api.history.v1 import History
out = []
for h in json.load(sys.stdin):
    x = History()
    x.ParseFromString(bytes.fromhex(h))
    for e in x.events:
        if e.WhichOneof("attributes") == "workflow_execution_signaled_event_attributes":
            a = e.workflow_execution_signaled_event_attributes
            if a.signal_name == "decide":
                args = [json.loads(p.data) for p in a.input.payloads]
                out.append({"event_id": e.event_id, "wall_ns": e.event_time.ToNanoseconds(), "args": args})
print(json.dumps(out))
"""


def arm_dir(name):
    return BUILD / "arms" / name if name == MUT else HERE / "arms" / name


def sql(url, q, *a):
    with psycopg.connect(url, autocommit=True) as c:
        return c.execute(q, a).fetchall()


def wall(s):
    return int(datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp() * 1e9)


def value(text):
    try:
        return json.loads(text)
    except (TypeError, ValueError):
        try:
            return pickle.loads(base64.b64decode(text))
        except Exception:
            return text


def probe(run, decision):
    off = time.time_ns() - time.monotonic_ns()
    pg, fam, d = run.pg.url, run.arm.split("-")[0], decision.encode()
    if fam == "dbos":
        q = " where destination_uuid = 'T' and topic = 'approval'"
        a = sql(pg, "select created_at_epoch_ms, message from dbos.notifications" + q)
        q = " where workflow_uuid = 'T' and function_name = 'DBOS.recv'"
        b = sql(
            pg, "select completed_at_epoch_ms, output from dbos.operation_outputs" + q
        )
        a, b = [r for r in a if value(r[1]) == decision], [
            r for r in b if value(r[1]) == decision
        ]
        ts = [r[0] * 1_000_000 for r in a + b if r[0]]
        where = f"dbos.notifications {len(a)}, operation_outputs DBOS.recv {len(b)}"
        a = a + b
    elif fam == "langgraph":
        a = sql(
            pg,
            "select c.checkpoint->>'ts' from checkpoints c left join checkpoint_blobs b"
            " on b.thread_id = c.thread_id and b.checkpoint_ns = c.checkpoint_ns"
            " and b.channel = 'decision'"
            " and b.version = c.checkpoint->'channel_versions'->>'decision'"
            " where c.thread_id = 'T' and (position(%s in b.blob) > 0"
            " or c.checkpoint->'channel_values'->>'decision' = %s)",
            d,
            decision,
        )
        b = sql(
            pg,
            "select channel from checkpoint_writes where thread_id = 'T'"
            " and channel in ('__resume__', 'decision') and position(%s in blob) > 0",
            d,
        )
        ts = [wall(r[0]) for r in a]
        where = f"checkpoints holding decision {len(a)}, pending writes {len(b)}"
        a = a + b
    elif fam == "temporal":
        url = pg.rsplit("/", 1)[0] + "/temporal"
        rows = sql(url, "select data from history_node")
        py = str(run.dir / ".venv" / "bin" / "python")
        hexes = json.dumps([bytes(r[0]).hex() for r in rows])
        p = subprocess.run(
            [py, "-c", DECODE], input=hexes, capture_output=True, text=True
        )
        a = [s for s in json.loads(p.stdout or "[]") if s["args"][2] == decision]
        ts = [s["wall_ns"] for s in a]
        where = f"history_node WorkflowExecutionSignaled decide {len(a)}"
    else:
        port = int(run.base_env["TRACKA_PORTS"]) + 1
        q = (
            "select j.appended_at, j.entry_json from sys_journal j"
            " join sys_invocation i on j.id = i.id where i.target_handler_name = 'run'"
        )
        req = urllib.request.Request(
            f"http://127.0.0.1:{port}/query",
            json.dumps({"query": q}).encode(),
            {"content-type": "application/json", "accept": "application/json"},
        )
        for i in range(60):
            try:
                rows = json.load(urllib.request.urlopen(req, timeout=30))["rows"]
                break
            except OSError:
                time.sleep(0.5)
        a = []
        for r in rows:
            e = json.loads(r["entry_json"] or "null") or {}
            ok = ((e.get("Notification") or {}).get("Signal") or {}).get("result") or {}
            if "Success" in ok and json.loads(bytes(ok["Success"])) == decision:
                a.append(r)
        ts = [wall(r["appended_at"]) for r in a if r["appended_at"]]
        where = f"sys_journal Signal notifications {len(a)} of {len(rows)} entries"
    return {"exists": bool(a), "t": min(ts) - off if ts else None, "where": where}


class Crash(Run):
    def __init__(self, name, style, seed, crash=True):
        point = "none" if style == "plain" else style
        super().__init__(str(arm_dir(name)), point, seed, "S-AP")
        self.arm, self.crash = name, crash
        self.R = RUNS / f"{name}-{style}-{seed}{'' if crash else '-nocrash'}"
        self.hc6 = {"window": False}

    def fault(self):
        kind = self.row["kind"]
        if not self.crash:
            return super().fault()
        aid = self.arm_fault(
            *(("T-I", "receipt") if kind == "none" else ("approver", "approval"))
        )
        self.start_worker()
        self.bg["submit"] = self.spawn("submit", self.cfg["submit"], "submit")
        if kind == "none":
            return self.window()
        m = self.reach()
        if not m:
            return
        if kind == "kill_at_approval":
            self.kill()
            self.release(aid)
            self.settle(aid)
        self.arm_fault("T-I", "receipt")
        d = threading.Thread(
            target=self.deliver,
            args=(m["req"]["task"], m["req"]["action"]),
            daemon=True,
        )
        d.start()
        self.threads.append(d)
        self.wait(lambda: self.reached or not d.is_alive())
        if not self.reached:
            if kind == "event_before_wait":
                self.release(aid)
                self.settle(aid)
                self.kill()
            self.start_worker()
        self.window()

    def window(self):
        if not self.reach():
            return
        self.hc6["window"] = True
        self.bg.clear()
        me, pids = f"TRACKA_RUN={self.R}".encode(), []
        for d in filter(str.isdigit, os.listdir("/proc")):
            try:
                env = open(f"/proc/{d}/environ", "rb").read().split(b"\0")
            except OSError:
                continue
            if me in env and any(e.startswith(b"TRACKA_WORKER=") for e in env):
                pids.append(int(d))
        t = jlog.now()
        for p in pids:
            try:
                os.kill(p, signal.SIGKILL)
            except ProcessLookupError:
                pass
        for name, p in self.workers:
            if name not in self.killed:
                p.wait()
                self.killed.add(name)
                jlog.append(
                    self.R / "markers.jsonl",
                    {"t": t, "event": "killed", "data": {"worker": name}},
                )
        self.hc6.update(kill=t, killed=len(pids))
        for i in range(1, self.arm_id + 1):
            self.release(i)
        self.settle(self.arm_id)
        for e in self.cfg["engines"]:
            self.engines[e["name"]].wait()
            self.start_engine(e)
        self.hc6["record"] = probe(self, "deny" if self.seed % 2 else "approve")
        self.start_worker()


def check(R):
    p = subprocess.run(
        [sys.executable, "-m", "check.check", str(R)],
        cwd=HERE,
        capture_output=True,
        text=True,
    )
    return json.loads(p.stdout)


def judge(name, style, seed, crash=True):
    r = Crash(name, style, seed, crash)
    if name.startswith("restate"):
        os.environ["CARGO_TARGET_DIR"] = f"{CARGO}-{name}"
    h = r.execute()
    R, x = r.R, r.hc6
    log = lambda s: jlog.read(R / "svc" / f"{s}.jsonl")
    ap = log("approver")
    posted = next((p for p in ap if p["kind"] == "posted"), None)
    tools = sorted(
        q["t"] for s in ("T-I", "T-F", "T-N") for q in log(s) if q["kind"] == "request"
    )
    ans = {a["call"]: a["answer"] for a in jlog.read(R / "answers.jsonl")}
    status = ((ans.get("state") or {}).get("task") or {}).get("status")
    c = check(R)
    o5 = {k["id"]: k["status"] for k in c["clauses"] if k["id"].startswith("O-5")}
    o5d = {
        k["id"]: k["detail"]
        for k in c["clauses"]
        if k["id"].startswith("O-5") and k["status"] != "pass"
    }
    dec = "deny" if seed % 2 else "approve"
    start = posted and posted["start"]
    rel = lambda t: None if t is None or start is None else round((t - start) / 1e6, 1)
    reasks = [
        a for a in ap if a["kind"] == "request" and a["t"] > x.get("kill", 1 << 62)
    ]
    kept = (
        status in (("done", "stopped_in_doubt") if dec == "approve" else ("denied",))
        and not reasks
    )
    if tools and start and tools[0] < start:
        v = "FAIL: tool request before deliver start"
    elif not x["window"] and crash:
        v = "window-not-reached"
    elif not crash:
        v = "no-crash"
    elif not kept:
        v = "FAIL: decision lost after the tool request was logged"
    else:
        v = "PASS"
    rec = x.get("record") or {}
    res = {
        "arm": name,
        "style": style,
        "seed": seed,
        "decision": dec,
        "result": v,
        "ms_from_deliver_start": {
            "deliver_end": rel(posted and posted["t"]),
            "first_tool_request": rel(tools[0] if tools else None),
            "kill": rel(x.get("kill")),
            "decision_record": rel(rec.get("t")),
        },
        "deliver_exit": posted and posted["exit"],
        "tool_before_deliver_return": bool(tools and posted and tools[0] < posted["t"]),
        "record": rec.get("where"),
        "record_exists": rec.get("exists"),
        "approval_requests_after_kill": len(reasks),
        "status": status,
        "harness": h["status"],
        "checker": c["verdict"],
        "O-5": o5,
        "O-5_detail": o5d,
        "other_non_pass": {
            k["id"]: k["detail"][:300]
            for k in c["clauses"]
            if k["status"] in ("fail", "unresolved") and not k["id"].startswith("O-5")
        },
        "invalid": c.get("invalid"),
    }
    OUT.parent.mkdir(exist_ok=True)
    with open(OUT, "a") as f:
        f.write(json.dumps(res) + "\n")
    return res


def mutant():
    d = BUILD / "arms" / MUT
    shutil.rmtree(d, ignore_errors=True)
    shutil.copytree(
        HERE / "arms" / "langgraph",
        d,
        ignore=shutil.ignore_patterns(".venv", "__pycache__"),
    )
    (d / ".venv").symlink_to(HERE / "arms" / "langgraph" / ".venv")
    shutil.copy(HERE / "policy.json", BUILD / "policy.json")
    lg = d / "lg.py"
    text = lg.read_text()
    for old, new in (
        (
            "def run(graph, cfg, value, prep=lambda: None):",
            'def run(graph, cfg, value, prep=lambda: None, durability="sync"):',
        ),
        (
            'context={"tries": tries}, durability="sync")',
            'context={"tries": tries}, durability=durability)',
        ),
        (
            "run(graph, cfg, Command(resume=decision))",
            'run(graph, cfg, Command(resume=decision), durability="exit")',
        ),
    ):
        assert text.count(old) == 1, old
        text = text.replace(old, new)
    lg.write_text(text)


def build():
    for a in ("restate", "restate-s2r"):
        t = f"{CARGO}-{a}"
        if not Path(t).exists() and Path("/tmp/tracka-restate-target").exists():
            shutil.copytree("/tmp/tracka-restate-target", t, symlinks=True)
        env = {**os.environ, "CARGO_TARGET_DIR": t}
        subprocess.run(
            [str(HERE / "arms" / a / "build.sh")],
            cwd=HERE / "arms" / a,
            env=env,
            check=True,
        )
    mutant()


def suite(jobs=2):
    cells = [
        (a, s, i, True) for a in ARMS for s in ("plain", "A09", "A10") for i in (0, 1)
    ]
    cells += [(MUT, "plain", i, True) for i in (0, 1, 2)] + [(MUT, "plain", 0, False)]

    def one(c):
        argv = [sys.executable, "-m", "validation.hc6.hc6", "one", *map(str, c)]
        p = subprocess.run(argv, cwd=HERE, capture_output=True, text=True)
        return p.stdout.strip() or f"{c} crashed: {p.stderr[-800:]}"

    with ThreadPoolExecutor(jobs) as ex:
        for res in ex.map(one, cells):
            print(res, flush=True)


def main():
    cmd, *a = sys.argv[1:]
    if cmd == "one":
        print(json.dumps(judge(a[0], a[1], int(a[2]), a[3:4] != ["False"])))
    elif cmd == "build":
        build()
    else:
        suite(*map(int, a))


if __name__ == "__main__":
    main()
