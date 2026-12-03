#!/usr/bin/env python3
"""Latency of the two candidate durable reads of one Restate account
(docs/DIRECTION_COMPARISON_PLAN.md 4.1, the settlement probe): a call to
the shared get handler through the ingress, and a SQL point query of the
state table through the admin API. Run it while load is on.

Usage: read_probe.py SECONDS FIRST COUNT   (accounts FIRST..FIRST+COUNT-1)
Prints one JSON line: per read, n, errors, p50/p99/max in microseconds.
"""
import json
import random
import struct
import sys
import time
import urllib.request

INGRESS, ADMIN = 18080, 19070


def key(n):
    return struct.pack("<QQ", 1, n + 1).hex()


def ingress(k):
    urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{INGRESS}/Acct/{k}/get", method="POST"),
                           timeout=10).read()


def sql(k):
    q = {"query": f"SELECT value_utf8 FROM state WHERE service_name = 'Acct' AND service_key = '{k}' AND key = 'bal'"}
    urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{ADMIN}/query", json.dumps(q).encode(),
                                                  {"content-type": "application/json", "accept": "application/json"}),
                           timeout=10).read()


def main(seconds, first, count):
    lat = {"ingress_get": [], "sql_state": []}
    errors = dict.fromkeys(lat, 0)
    end = time.time() + float(seconds)
    while time.time() < end:
        k = key(int(first) + random.randrange(int(count)))
        for name, f in (("ingress_get", ingress), ("sql_state", sql)):
            t = time.perf_counter_ns()
            try:
                f(k)
                lat[name].append((time.perf_counter_ns() - t) // 1000)
            except OSError:
                errors[name] += 1
        time.sleep(0.02)
    out = {}
    for name, v in lat.items():
        v.sort()
        q = lambda p: v[min(len(v) - 1, int(p * len(v)))] if v else None  # noqa: E731
        out[name] = {"n": len(v), "errors": errors[name], "p50_us": q(0.5), "p99_us": q(0.99), "max_us": v[-1] if v else None}
    print(json.dumps(out))


if __name__ == "__main__":
    main(*sys.argv[1:])
