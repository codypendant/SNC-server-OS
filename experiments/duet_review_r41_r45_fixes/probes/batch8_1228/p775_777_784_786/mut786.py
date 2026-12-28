import sys
p = "src/net/client.cpp"; s = open(p).read()
name = sys.argv[1]
def rep(o, n):
    global s
    assert s.count(o) == 1, (o, s.count(o)); s = s.replace(o, n)
ACC = "  return st == Status::E_NOT_FOUND || st == Status::E_MOVED || st == Status::E_MIGRATING || st == Status::E_OVERLOADED;"
if name in ("topo_any", "topo_okset"):
    rep("  q.kind = wire::Kind::DELETE;\n  return write_all", "  q.kind = wire::Kind::TOPOLOGY;\n  return write_all")
if name.startswith("exec0"):
    rep("  q.kind = wire::Kind::DELETE;\n  return write_all", "  q.kind = wire::Kind::EXEC;\n  q.op = 0;\n  return write_all")
if name.endswith("_any"):
    rep(ACC, "  (void)st; return true;")
if name == "topo_okset":
    rep(ACC, "  return st == Status::OK || st == Status::E_NOT_FOUND || st == Status::E_MOVED || st == Status::E_MIGRATING || st == Status::E_OVERLOADED;")
open(p, "w").write(s)
if "nofake" in sys.argv[2:]:
    t = "tests/test_late_copy.cpp"; u = open(t).read(); assert u.count("    client_probe(n);\n") == 1
    open(t, "w").write(u.replace("    client_probe(n);\n", "    // client_probe(n);\n"))
if "oldtest" in sys.argv[2:]:
    import subprocess; subprocess.run(["git", "checkout", "origin/main", "--", "tests/test_late_copy.cpp"], check=True)
    t = "tests/test_late_copy.cpp"; u = open(t).read(); assert u.count("    client_probe(n);\n") == 1
    open(t, "w").write(u.replace("    client_probe(n);\n", "    // client_probe(n);\n"))
