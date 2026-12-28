#!/usr/bin/env python3
"""Which printed texts extract.py takes for refusals. A refusal it takes for log wording could change unseen."""
import extract

ONE, TWO = 'std::fprintf(stderr, "alpha refused\\n");', 'std::fprintf(stderr, "beta refused\\n");'
CASES = [
    (f"if (q) {{ {ONE} return false; }}", 1),
    (f"if (q) {{ q = 1; }} else {{ {ONE} return false; }}", 1),
    (f"if (q) {{ q = 1; }} else {{ {ONE} return 0; }}", 1),
    (f"if (q) {{ {ONE} }} else {{ {TWO} }} return 2;", 2),
    (f"if (q) {ONE} else {TWO} return false;", 2),
    (f"if (q) {{ {ONE} }} else if (q > 1 &&\n q < 5) {{ {TWO} }} return 2;", 2),
    (f"if (q) {{ {ONE} }} else if (int r = f({{}}); r < 0) {{ {TWO} }} return 2;", 2),
    (f"if (q) {{ {ONE} }} else if (q.orelse) [[unlikely]] {{ {TWO} }} return 2;", 2),
    (f"if (q) {{ {ONE} }} else if (a) for (int i : q) {{ {TWO} }} return 2;", 2),
    *((f"if (q) {{ {ONE} }} else {{ {TWO} }} {leave};", 2) for leave in (
        "return false", "return nullptr", "std::exit(2)", "::_exit(2)", "std::abort()", "throw StartExit{2}", "usage()")),
    *((f"if (q) {{ {ONE} {leave}; }}", 1) for leave in (
        "std::fflush(stderr); return 2", "std::exit(2)", "::_exit(2)", "std::abort()", "throw StartExit{2}", "usage()")),
    (f"if (q) {{ {ONE} }} std::exit(2);", 1),
    (f"if (q) {{ q = 1; }} else {{ {ONE} }} return true;", 0),
    (f"if (q) {{ {ONE} }} return 2;", 0),
    (f"if (q) {{ q = 1; }} else {{ q = 2; {ONE} }} return 2;", 0),
    (f"{ONE} q = 1;", 0),
]
for code, want in CASES:
    rows = []
    extract.messages(code, "tools/x.cpp", "x", lambda key, said, pos: rows.append(key))
    got = [r for r in rows if r.startswith("refuse.")]
    assert len(got) == want, (code, rows)
print("test_extract: ok")
