"""Offline purchase recovery model. No SNC, Boruna, live supplier or credentials."""
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory


def require(ok, message):
    if not ok:
        raise AssertionError(message)


def open_db(root, name):
    db = sqlite3.connect(root / name)
    db.execute("PRAGMA synchronous=FULL")
    return db


def worker(root, crash):
    local = open_db(root, "orders")
    remote = open_db(root, "supplier")
    with local:
        local.execute("CREATE TABLE decision(id TEXT PRIMARY KEY, amount INT, policy TEXT, ceiling INT)")
        local.execute("CREATE TABLE policy(version TEXT PRIMARY KEY, ceiling INT)")
        local.execute("INSERT INTO policy VALUES ('v12',10000)")
        local.execute("CREATE TABLE result(id TEXT PRIMARY KEY, receipt TEXT)")
        local.execute("INSERT INTO decision VALUES ('P1',8400,'v12',10000)")
    with remote:
        # No uniqueness constraint. Tests can inject contradictory sales.
        remote.execute("CREATE TABLE sales(id TEXT, amount INT, receipt TEXT)")
    if crash == "before":
        os._exit(42)
    with remote:
        remote.execute("INSERT INTO sales VALUES ('P1',8400,'R1')")
    if crash == "accepted":
        os._exit(42)
    with local:
        local.execute("INSERT INTO result VALUES ('P1','R1')")
    os._exit(42)


def needs_approval(local, amount, version):
    ceiling, = local.execute("SELECT ceiling FROM policy WHERE version=?", (version,)).fetchone()
    return amount > ceiling


def recover(local, remote, lookup):
    key, amount, policy, limit = local.execute("SELECT * FROM decision").fetchone()
    require((key, policy, limit, amount) == ("P1", "v12", 10000, 8400), "historical input drift")
    if local.execute("SELECT receipt FROM result WHERE id=?", (key,)).fetchone():
        return "recorded"
    if not lookup:
        return "unknown"
    sales = remote.execute("SELECT amount, receipt FROM sales WHERE id=?", (key,)).fetchall()
    if len(sales) != 1 or sales[0][0] != amount or not sales[0][1]:
        return "unknown"
    with local:
        local.execute("INSERT INTO result VALUES (?,?)", (key, sales[0][1]))
    return "reconciled"


def check_case(root, case):
    crash = case if case in ("before", "recorded") else "accepted"
    child = subprocess.run([sys.executable, "-I", __file__, str(root), crash], timeout=15)
    require(child.returncode == 42, "missed crash point")
    local = open_db(root, "orders")
    remote = open_db(root, "supplier")
    try:
        with remote:
            if case == "duplicate":
                remote.execute("INSERT INTO sales VALUES ('P1',8400,'R2')")
            elif case == "conflict":
                remote.execute("INSERT INTO sales VALUES ('P1',9100,'R2')")
            elif case == "wrong_amount":
                remote.execute("UPDATE sales SET amount=9100")
            elif case == "wrong_id":
                remote.execute("UPDATE sales SET id='P2'")
        with local:
            v13 = 9000 if case == "higher_limit" else 5000
            local.execute("INSERT INTO policy VALUES ('v13',?)", (v13,))
            if case == "drift":
                local.execute("UPDATE decision SET ceiling=9000")
        remote.execute("PRAGMA query_only=ON")
        if case == "drift":
            try:
                recover(local, remote, True)
            except AssertionError as exc:
                require(str(exc) == "historical input drift", "unexpected refusal")
            else:
                raise AssertionError("drift accepted")
            seen = ["refused"]
        else:
            seen = [recover(local, remote, lookup) for lookup in (False, True, True)]
            expected = {"accepted": ["unknown", "reconciled", "recorded"],
                        "recorded": ["recorded"] * 3}
            require(seen == expected.get("accepted" if case == "higher_limit" else case, ["unknown"] * 3), f"{case}: bad recovery")
        count = {"before": 0, "duplicate": 2, "conflict": 2}.get(case, 1)
        require(remote.execute("SELECT count(*) FROM sales").fetchone()[0] == count, "sales")
        wanted = [("P1", "R1")] if case in ("accepted", "recorded", "higher_limit") else []
        require(local.execute("SELECT * FROM result").fetchall() == wanted, "receipt mismatch")
        print(case, *seen, "sales", count)
        if case in ("accepted", "higher_limit"):
            local.execute("PRAGMA query_only=ON")
            amount, = local.execute("SELECT amount FROM decision").fetchone()
            require(not needs_approval(local, amount, "v12"), "v12")
            if case == "higher_limit":
                require(not needs_approval(local, amount, "v13"), "v13 control")
                return
            require(needs_approval(local, amount, "v13"), "v13")
            require(not needs_approval(local, 5000, "v13"), "equality")
            require(needs_approval(local, 5001, "v13"), "above threshold")
            print("8400 allowed under v12, approval required under v13")
    finally:
        remote.close()
        local.close()


def run():
    for case in ("before", "accepted", "recorded", "duplicate", "conflict",
                 "wrong_amount", "wrong_id", "drift", "higher_limit"):
        with TemporaryDirectory() as tmp:
            check_case(Path(tmp), case)


if __name__ == "__main__":
    if len(sys.argv) == 3:
        worker(Path(sys.argv[1]), sys.argv[2])
    else:
        run()
