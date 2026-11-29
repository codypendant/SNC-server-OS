import json
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ARMS = HERE.parent / "arms"
LANG = {
    ".py": "python",
    ".rs": "rust",
    ".sh": "shell",
    ".json": "json",
    ".toml": "toml",
}
COMMENT = {".py": "#", ".rs": "//", ".sh": "#", ".toml": "#"}
SKIP = re.compile(r"(Cargo\.lock|\.lock|\.gitignore|rust-toolchain\.toml)$")


def logical(path, line):
    s = line.strip()
    c = COMMENT.get(path.suffix)
    if not s or (c and s.startswith(c)) or re.fullmatch(r"[\W_]*", s):
        return False
    return not (path.suffix == ".py" and re.fullmatch(r'(r?"""|\'\'\').*', s))


def count(arm):
    files = subprocess.run(
        ["git", "ls-files", "."], cwd=ARMS / arm, capture_output=True, text=True
    ).stdout.split()
    labels = {
        k: json.loads((HERE / k / f"{arm}.json").read_text())["files"] for k in "AB"
    }
    out = {"lines": {}, "N": {}, "agree_on_N": None, "missing_labels": []}
    either = both = 0
    for f in files:
        p = ARMS / arm / f
        if SKIP.search(f) or p.suffix not in LANG:
            continue
        lang = LANG[p.suffix]
        for i, line in enumerate(p.read_text().splitlines(), 1):
            if not logical(p, line):
                continue
            out["lines"][lang] = out["lines"].get(lang, 0) + 1
            la = [labels[k].get(f, {}).get(str(i), {}).get("label") for k in "AB"]
            if None in la:
                out["missing_labels"].append(f"{f}:{i}")
            n = [x == "N" for x in la]
            either += any(n)
            both += all(n)
            if all(n):
                out["N"][lang] = out["N"].get(lang, 0) + 1
    out["either_N"], out["both_N"] = either, both
    out["agree_on_N"] = both / either if either else None
    return out


if __name__ == "__main__":
    print(json.dumps({a: count(a) for a in sys.argv[1:]}, indent=1))
