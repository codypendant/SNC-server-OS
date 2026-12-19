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
        local.execute("CREATE TABLE result(id TEXT PRIMARY KEY, receipt TEXT)")
        local.execute("INSERT INTO decision VALUES ('P1',8400,'v12',10000)")
    with remote:
        # No uniqueness constraint on the key. A blind retry would really duplicate.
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


def recover(local, remote, lookup):
    key, amount, policy, limit = local.execute("SELECT * FROM decision").fetchone()
    require((policy, limit, amount) == ("v12", 10000, 8400), "historical input drift")
    if local.execute("SELECT receipt FROM result WHERE id=?", (key,)).fetchone():
        return "recorded"
    if not lookup:
        return "unknown"
    receipt = remote.execute("SELECT receipt FROM sales WHERE id=? AND amount=?",
                             (key, amount)).fetchall()
    if len(receipt) != 1:
        return "unknown"
    with local:
        local.execute("INSERT INTO result VALUES (?,?)", (key, receipt[0][0]))
    return "reconciled"


def run():
    for crash in ("before", "accepted", "recorded"):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            child = subprocess.run([sys.executable, __file__, tmp, crash], timeout=15)
            require(child.returncode == 42, "missed crash point")
            local = open_db(root, "orders")
            remote = open_db(root, "supplier")
            remote.execute("PRAGMA query_only=ON")
            seen = [recover(local, remote, lookup) for lookup in (False, True, True)]
            expected = {"before": ["unknown"] * 3,
                        "accepted": ["unknown", "reconciled", "recorded"],
                        "recorded": ["recorded"] * 3}
            require(seen == expected[crash], "bad recovery")
            count = int(crash != "before")
            require(remote.execute("SELECT count(*) FROM sales").fetchone()[0] == count, "sales")
            require(local.execute("SELECT receipt FROM result").fetchall() == [("R1",)] * count,
                    "receipt mismatch")
            local.execute("PRAGMA query_only=ON")
            amount, ceiling = local.execute("SELECT amount, ceiling FROM decision").fetchone()
            require(amount <= ceiling and amount > 5000, "v13 should require approval")
            print(crash, *seen, "sales", count, "v13 requires approval")
            local.close()
            remote.close()


if __name__ == "__main__":
    if len(sys.argv) == 3:
        worker(Path(sys.argv[1]), sys.argv[2])
    else:
        run()
