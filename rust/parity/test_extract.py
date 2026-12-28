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
    (f"if (q) {{ q = 1; }} else {{ {ONE} }} return true;", 0),
    (f"{ONE} q = 1;", 0),
]
for code, want in CASES:
    rows = []
    extract.messages(code, "tools/x.cpp", "x", lambda key, said, pos: rows.append(key))
    got = [r for r in rows if r.startswith("refuse.")]
    assert len(got) == want, (code, rows)
print("test_extract: ok")
