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

from .verdict import control, verdict
import tracka.run
from tracka.run import HERE, Run

HC6 = Path(__file__).resolve().parent
BUILD = HC6 / "build"
RUNS = Path("/tmp/tracka-hc6-runs")
CARGO = "/tmp/tracka-hc6-cargo"
OUT = HC6 / "results" / "hc6-r3.jsonl"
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
CTL = ("missing", "late")
COMMIT = "(extract(epoch from pg_xact_commit_timestamp(xmin)) * 1e9)::bigint"
RESTATE_SRC = (
    "restate v1.8.1: crates/worker/src/partition/rpc/append_signal.rs proposes the signal"
    " with ReplyOn::Commit, and crates/ingress-http/src/handler/awakeables.rs answers 202"
    " only after send_signal returns; the arm's deliver fails unless that call is 2xx."
    " So the signal is committed to Bifrost before deliver returns, and the deliver"
    " return time is a late bound on persistence. The journal appended_at is the Bifrost"
    " record creation time (state_machine/entries/mod.rs: record_created_at), an early"
    " bound, so it is kept only as engine_t"
)
DECODE = """
import json, sys
from temporalio.api.history.v1 import History
out = []
for i, h in enumerate(json.load(sys.stdin)):
    x = History()
    x.ParseFromString(bytes.fromhex(h))
    for e in x.events:
        if e.WhichOneof("attributes") == "workflow_execution_signaled_event_attributes":
            a = e.workflow_execution_signaled_event_attributes
            if a.signal_name == "decide":
                args = [json.loads(p.data) for p in a.input.payloads]
                out.append({"row": i, "wall_ns": e.event_time.ToNanoseconds(), "args": args})
print(json.dumps(out))
"""


class CommitTsPG(tracka.run.PG):
    def start(self):
        conf = self.data / "postgresql.conf"
        if "\ntrack_commit_timestamp = on" not in conf.read_text():
            with open(conf, "a") as f:
                f.write("track_commit_timestamp = on\n")
        super().start()


tracka.run.PG = CommitTsPG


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


def restate_rows(run):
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
    for _ in range(60):
        try:
            return json.load(urllib.request.urlopen(req, timeout=30))["rows"]
        except OSError:
            time.sleep(0.5)
    raise RuntimeError("restate /query failed for 30 s")


def probe(run, decision):
    try:
        return read_record(run, decision)
    except Exception as e:
        return {"error": repr(e)[:300]}


def read_record(run, decision):
    off = time.time_ns() - time.monotonic_ns()
    pg, fam, d = run.pg.url, run.arm.split("-")[0], decision.encode()
    src, engine = "pg_xact_commit_timestamp", []
    if fam == "dbos":
        q = f"select {COMMIT}, created_at_epoch_ms, message from dbos.notifications"
        a = sql(pg, q + " where destination_uuid = 'T' and topic = 'approval'")
        q = f"select {COMMIT}, completed_at_epoch_ms, output from dbos.operation_outputs"
        b = sql(pg, q + " where workflow_uuid = 'T' and function_name = 'DBOS.recv'")
        a = [r for r in a if value(r[2]) == decision]
        b = [r for r in b if value(r[2]) == decision]
        where = f"dbos.notifications {len(a)}, operation_outputs DBOS.recv {len(b)}"
        rows = a + b
        engine = [r[1] * 1_000_000 for r in rows if r[1]]
    elif fam == "langgraph":
        a = sql(
            pg,
            f"select {COMMIT}, checkpoint->>'ts' from checkpoints where thread_id = 'T'"
            " and checkpoint->'channel_values'->>'decision' = %s",
            decision,
        )
        b = sql(
            pg,
            f"select {COMMIT} from checkpoint_blobs where thread_id = 'T'"
            " and channel = 'decision' and position(%s in blob) > 0",
            d,
        )
        c = sql(
            pg,
            f"select {COMMIT} from checkpoint_writes where thread_id = 'T'"
            " and channel in ('__resume__', 'decision') and position(%s in blob) > 0",
            d,
        )
        where = f"checkpoints {len(a)}, checkpoint_blobs {len(b)}, checkpoint_writes {len(c)}"
        rows = a + b + c
        engine = [wall(r[1]) for r in a]
    elif fam == "temporal":
        url = pg.rsplit("/", 1)[0] + "/temporal"
        hist = sql(url, f"select {COMMIT}, data from history_node")
        py = str(run.dir / ".venv" / "bin" / "python")
        hexes = json.dumps([bytes(r[1]).hex() for r in hist])
        p = subprocess.run(
            [py, "-c", DECODE], input=hexes, capture_output=True, text=True, check=True
        )
        sig = [s for s in json.loads(p.stdout) if s["args"][2] == decision]
        rows = [hist[s["row"]] for s in sig]
        where = f"history_node rows with WorkflowExecutionSignaled decide {len(rows)}"
        engine = [s["wall_ns"] for s in sig]
    else:
        src, rows = "deliver_return_after_commit", []
        for r in restate_rows(run):
            e = json.loads(r["entry_json"] or "null") or {}
            ok = ((e.get("Notification") or {}).get("Signal") or {}).get("result") or {}
            if "Success" in ok and json.loads(bytes(ok["Success"])) == decision:
                rows.append((wall(r["appended_at"]) if r["appended_at"] else None,))
        where = f"sys_journal Signal notifications {len(rows)}"
        engine, rows = [r[0] for r in rows], [(None,)] if rows else []
    ts = [r[0] for r in rows]
    mono = lambda xs: min(xs) - off if xs and None not in xs else None
    return {
        "exists": bool(rows),
        "t": mono(ts),
        "source": src,
        "engine_t": mono(engine),
        "where": where,
        **({"justification": RESTATE_SRC} if src.startswith("deliver") else {}),
    }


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


def judge(name, style, seed, crash=True, ctl=None):
    r = Crash(name, style, seed, crash)
    if ctl:
        r.R = r.R.with_name(f"{r.R.name}-ctl-{ctl}")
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
    tool, real = tools[0] if tools else None, x.get("record")
    if real and real.get("source") == "deliver_return_after_commit" and real["exists"]:
        ok = posted and posted["exit"] == 0
        real = {**real, "t": posted["t"] if ok else None}
    rec = control(ctl, real or {}, tool) if ctl else real
    v = verdict(start, tool, x.get("kill"), rec, crash, x["window"], kept)
    rec = rec or {}
    res = {
        "arm": name,
        "style": style,
        "seed": seed,
        "decision": dec,
        "result": v,
        "control": ctl,
        "recovered": kept,
        "ms_from_deliver_start": {
            "deliver_end": rel(posted and posted["t"]),
            "first_tool_request": rel(tools[0] if tools else None),
            "kill": rel(x.get("kill")),
            "decision_record": rel(rec.get("t")),
            "engine_record_time": rel(rec.get("engine_t")),
        },
        "record_source": rec.get("source"),
        "record_error": rec.get("error"),
        "real_record": real if ctl else None,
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
    cells += [(a, "plain", 0, True, k) for a in ("langgraph", "dbos") for k in CTL]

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
        crash, ctl = a[3:4] != ["False"], (a[4:5] or [None])[0]
        print(json.dumps(judge(a[0], a[1], int(a[2]), crash, ctl)))
    elif cmd == "build":
        build()
    else:
        suite(*map(int, a))


if __name__ == "__main__":
    main()
