#!/usr/bin/env python3
"""Latency of the two candidate durable reads of one Restate account
(docs/DIRECTION_COMPARISON_PLAN.md 4.1, the settlement probe): a call to
the shared get handler through the ingress, and a SQL point query of the
state table through the admin API. Run it while load is on.

It first waits until accounts 0..FIRST+COUNT-1 all exist (the load phase is
over), then SETTLE more seconds (the warm-up), then measures for SECONDS. The two
reads go in random order on the same key, so neither always warms the other.

Usage: read_probe.py SETTLE SECONDS FIRST COUNT   (accounts FIRST..FIRST+COUNT-1)
Prints one JSON line: per read, n, errors, p50/p99/max in microseconds, and
the SQL read's query plan (it spans every partition).
"""
from http.client import HTTPException
import json
import random
import struct
import sys
import time
import urllib.request

INGRESS, ADMIN = 18080, 19070
SQL = "SELECT value_utf8 FROM state WHERE service_name = 'Acct' AND service_key = '{}' AND key = 'bal'"


def key(n):
    return struct.pack("<QQ", 1, n + 1).hex()


def ingress(k):
    urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{INGRESS}/Acct/{k}/get", method="POST"),
                           timeout=10).read()


def sql(k):
    return query(SQL.format(k))


def query(text):
    q = {"query": text}
    with urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{ADMIN}/query", json.dumps(q).encode(),
                                                       {"content-type": "application/json",
                                                        "accept": "application/json"}), timeout=10) as r:
        return json.load(r)["rows"]


def main(settle, seconds, first, count):
    deadline = time.time() + 600
    while True:
        try:
            if query("SELECT count(*) AS n FROM state WHERE service_name = 'Acct' AND key = 'bal'")[0]["n"] \
                    >= int(first) + int(count):
                break
        except (OSError, HTTPException, ValueError):
            pass
        if time.time() > deadline:
            sys.exit("accounts never all created")
        time.sleep(1)
    time.sleep(float(settle))
    lat = {"ingress_get": [], "sql_state": []}
    errors, first_error = dict.fromkeys(lat, 0), {}
    end = time.time() + float(seconds)
    while time.time() < end:
        k = key(int(first) + random.randrange(int(count)))
        for name, f in random.sample((("ingress_get", ingress), ("sql_state", sql)), 2):
            t = time.perf_counter_ns()
            try:
                f(k)
                lat[name].append((time.perf_counter_ns() - t) // 1000)
            except (OSError, HTTPException, ValueError) as e:
                errors[name] += 1
                first_error.setdefault(name, repr(e)[:200])
        time.sleep(0.02)
    out = {}
    for name, v in lat.items():
        v.sort()
        q = lambda p: v[min(len(v) - 1, int(p * len(v)))] if v else None  # noqa: E731
        out[name] = {"n": len(v), "errors": errors[name], "p50_us": q(0.5), "p99_us": q(0.99), "max_us": v[-1] if v else None,
                     "first_error": first_error.get(name)}
    try:
        out["sql_plan"] = query(f"EXPLAIN {SQL.format(key(int(first)))}")
    except (OSError, HTTPException, ValueError) as e:
        out["sql_plan"] = repr(e)[:200]
    print(json.dumps(out))


if __name__ == "__main__":
    main(*sys.argv[1:])
