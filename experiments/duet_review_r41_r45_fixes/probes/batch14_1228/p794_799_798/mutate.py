#!/usr/bin/env python3
"""mutate.py FILE FROM TO [FROM2 TO2]: replace each FROM (must occur once); FROM=MOVE_PORTS or MOVE_N2: move code."""
import sys
p = sys.argv[1]; s = open(p).read()
args = sys.argv[2:]
if args[0] == "MOVE_PORTS":
    blk = s[s.index("    let ports: Vec<u16>"):s.index("    if flags.space_uuid")]
    s = s.replace(blk, "")
    anchor = "    let shards = shards.unwrap_or_else(|e| refuse(e, dir));\n"
    assert s.count(anchor) == 1; s = s.replace(anchor, anchor + blk)
elif args[0] == "MOVE_N2":
    start = s.index("            if sb.lease_hi == 0 || sb.lease_authority == 0 {")
    end = s.index("            }\n", s.index("                ));\n", start)) + len("            }\n")
    blk = s[start:end]; s = s[:start] + s[end:]
    anchor = "            if !node::is_primary(dir) {"
    assert s.count(anchor) == 1; s = s.replace(anchor, blk + anchor)
else:
    pairs = list(zip(args[0::2], args[1::2]))
    for a, b in pairs:
        if s.count(a) != 1: print("count", s.count(a), repr(a[:60])); sys.exit(1)
        s = s.replace(a, b)
open(p, "w").write(s)
