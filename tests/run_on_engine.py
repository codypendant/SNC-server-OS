#!/usr/bin/env python3
"""The Python process tests with either engine's server behind the name snc_server.

ENGINE is "cxx" (BUILD's own snc_server) or the path of snc_rs_server. The tests are not changed: they get a build
directory whose snc_server is that binary, whose snc_ctl is the snc_rs_ctl beside it, and whose other programs are
BUILD's. rust_tests.txt says what each test
waits for on Rust; every test that names snc_server, or imports a module that does, needs a row there.

Prints one line per row: pass, fail, "not yet: needs ...", or "starts no server". A row that should pass and does not
is a failure. With --all the waiting rows run too: one that passes, or whose server refused for a capability the row
does not name, is a failure, so the list cannot go stale. A waiting row must meet a refusal it names, or, with "; seen
TEXT", print TEXT: any other reason to fail, a broken server above all, is a failure too.

--part K/N: every Nth row only, from the Kth.

Usage: run_on_engine.py BUILD ENGINE [--all] [--part K/N] [TEST...]
"""
import glob
import os
import re
import signal
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
REFUSAL = re.compile(r"^snc_rs_server: .* is not built yet: needs (.*)$", re.M)
TIMEOUT = {"cxx": 2400, "pass": 600, "waiting": 180}


def rows():
    out = []
    for line in open(os.path.join(HERE, "rust_tests.txt")):
        if line.strip() and not line.startswith("#"):
            cmd, state = (x.strip() for x in line.split(" : "))
            assert state in ("pass", "starts no server") or state.startswith("needs "), line
            out.append((cmd.split(), state))
    listed = {cmd[0] for cmd, _ in out}
    lab = os.path.join(HERE, "..", "bench", "lab", "lab.py")
    text = {os.path.basename(f)[:-3]: open(f).read() for f in [*glob.glob(os.path.join(HERE, "*.py")), lab]}
    named = {m for m in text if "snc_server" in text[m]}
    imports = {m: set(re.findall(r"^\s*(?:import|from) (\w+)", t, re.M)) for m, t in text.items()}
    while more := {m for m in text.keys() - named if named & imports[m]}:
        named |= more
    named = {f"{m}.py" for m in named if m.startswith("test_")}
    assert listed == named, f"rust_tests.txt lacks {sorted(named - listed)}, has no use for {sorted(listed - named)}"
    return out


def build_dir(work, build, engine, keep_stderr):
    """BUILD with the engine as snc_server, or a script that becomes the engine and copies its stderr to WORK."""
    d = os.path.join(work, "build")
    os.mkdir(d)
    for f in os.listdir(build):
        if f not in ("snc_server", "snc_ctl"):
            os.symlink(os.path.join(build, f), os.path.join(d, f))
    os.symlink(os.path.join(os.path.dirname(engine), "snc_rs_ctl"), os.path.join(d, "snc_ctl"))
    server = os.path.join(d, "snc_server")
    if keep_stderr:
        with open(server, "w") as f:
            f.write(f'#!/bin/bash\nexec "{engine}" "$@" 2> >(exec tee "{work}/stderr.$$" >&2)\n')
        os.chmod(server, 0o755)
    else:
        os.symlink(engine, server)
    return d


def run(cmd, build, timeout):
    """(passed, output) of one test; every process it leaves behind is killed."""
    p = subprocess.Popen([sys.executable, os.path.join(HERE, cmd[0]), build, *cmd[1:]], stdout=subprocess.PIPE,
                         stderr=subprocess.STDOUT, text=True, errors="replace", start_new_session=True,
                         cwd=os.path.dirname(HERE))
    try:
        out = p.communicate(timeout=timeout)[0]
        return p.returncode == 0, out
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL)
        return False, p.communicate()[0] + f"\nrun_on_engine: timed out after {timeout} s"
    finally:
        try:
            os.killpg(p.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass


def verdict(cmd, state, build, engine, run_all):
    if engine == "cxx":
        ok, out = run(cmd, build, TIMEOUT["cxx"])
        return ("pass" if ok else "fail"), out
    waiting = state.startswith("needs ")
    if state == "starts no server" or waiting and not run_all:
        return (f"not yet: {state.partition('; seen ')[0]}" if waiting else state), ""
    with tempfile.TemporaryDirectory(prefix="snc-engine-") as work:
        ok, out = run(cmd, build_dir(work, build, engine, waiting), TIMEOUT["waiting" if waiting else "pass"])
        logs = [open(f, errors="replace").read() for f in glob.glob(f"{work}/stderr.*")]
        refused = {c for text in logs for c in REFUSAL.findall(text)}
    if not waiting:
        return ("pass" if ok else "fail"), out
    if ok:
        return "fail: passes now, so its row in rust_tests.txt is out of date", out
    needs, _, seen = state.partition("; seen ")
    unnamed = refused - set(needs[len("needs "):].split(", "))
    if unnamed:
        return f"fail: the server also refused for {', '.join(sorted(unnamed))}, which its row does not name", out
    if seen not in out if seen else not refused:
        return f"fail: not for what its row says ({seen or 'a refusal by name'})", out
    return f"not yet: {needs}", ""


def main():
    args = [a for a in sys.argv[1:] if a != "--all"]
    part, parts = 1, 1
    if "--part" in args:
        i = args.index("--part")
        part, parts = map(int, args[i + 1].split("/"))
        assert 1 <= part <= parts
        del args[i:i + 2]
    build, engine = os.path.abspath(args[0]), args[1]
    if engine != "cxx":
        engine = os.path.abspath(engine)
        assert os.access(engine, os.X_OK), engine
    only = {a if a.endswith(".py") else a + ".py" for a in args[2:]}
    todo = [r for r in rows() if not only or r[0][0] in only]
    assert only <= {r[0][0] for r in todo}, f"no row for {sorted(only - {r[0][0] for r in todo})}"
    count = {}
    for cmd, state in todo[part - 1::parts]:
        v, out = verdict(cmd, state, build, engine, "--all" in sys.argv)
        if v.startswith("fail"):
            print(out)
        print(f"{' '.join(cmd)}: {v}", flush=True)
        k = v.split(":")[0]
        count[k] = count.get(k, 0) + 1
    print(f"run_on_engine {os.path.basename(engine)}: " + ", ".join(f"{n} {k}" for k, n in sorted(count.items())))
    sys.exit(1 if "fail" in count else 0)


if __name__ == "__main__":
    main()
