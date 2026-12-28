"""Duet probe: torn_flush.py-style reader. argv[1] = rule (today|none|K|C). Directories on stdin; prints ok LAST / refused."""
import sys
sys.path.insert(0, "/tmp/duet827c/out/probes")
import rulec_check as rc
rule = sys.argv[1]
for line in sys.stdin:
    v = rc.verdicts(line.strip() + "/wal/s000")[rule]
    print(f"{v[0]} {v[1]}" if v[0] == "ok" else f"refused {v[1].replace(' ', '_')}")
