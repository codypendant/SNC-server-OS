import json, sys, re
for line in open(sys.argv[1]):
    m = re.match(r"(SAME|DIFF) (\S+) (\{.*\})$", line.strip())
    if not m: 
        if line.startswith(("INMEM","TWICE")): print("   ", line.strip()[:250])
        continue
    r = json.loads(m.group(3)); c, s = r["cxx"], r["rs"]
    run = lambda x: x["code"] in ("HUNG", "started")
    if run(c) and run(s): k = "same(both start)"
    elif c["code"] == s["code"] and c["last"] == s["last"]: k = "same"
    else: k = "DIFF"
    fmt = lambda x: "start" if run(x) else f'{x["code"]}: {x["last"][:150]}'
    print(f"{k:17} {m.group(2):38} C++ {fmt(c)} | Rust {fmt(s)}" if k=="DIFF" else f"{k:17} {m.group(2):38} {fmt(c)[:110]}")
