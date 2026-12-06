#!/usr/bin/env python3
"""Card docs/r640/TB_B2_SNC_RECOVER.md steps 3 to 8, run as written against a sandbox (fake repo, stub harness,
local origin) with failures injected: each check must stop with exit 1, write no gate file, launch nothing and
publish nothing. Run from the repository root."""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

CARD = open("docs/r640/TB_B2_SNC_RECOVER.md").read()
STUB_B2 = '''import os, signal, subprocess
def kill_create_s(runs):
    if os.environ.get("CARD_AIM_FAIL"):
        raise ValueError("no aim")
    return 0.38
def kill_tree(pid):
    os.kill(pid, signal.SIGKILL)
'''
STUB_SNC = '''import json, os, sys
print(open(os.environ["CARD_IDENTITY"]).read())
sys.exit(int(os.environ.get("CARD_IDENTITY_RC", "0")))
'''
STUB_RECOVER = '''import json, os, sys
d = sys.argv[2]
open(f"{d}/acks", "w").write("".join(f"a {i:032x} {i + 1:032x} {i} {i + 5}\\n" for i in range(5000)))
open(f"{d}/load.txt", "w").write("load: 1001024 objects in 10.00s\\n")
open(f"{d}/server.log", "w").write("server\\n")
rc = int(os.environ.get("CARD_RECOVER_RC", "0"))
print(json.dumps({"recovery": None if rc == 2 else {"settle_s": 3.1}, "aim": sys.argv[4]}))
sys.exit(rc)
'''


def blocks():
    """{step: [bash blocks]} of the card."""
    out, step = {}, None
    for part in re.split(r"^(## \d+\..*)$", CARD, flags=re.M):
        m = re.match(r"## (\d+)\.", part)
        if m:
            step = int(m.group(1))
        elif step:
            out[step] = re.findall(r"```bash\n(.*?)```", part, re.S)
    return out


class Box:
    def __init__(self):
        self.t = tempfile.mkdtemp(prefix="snc-card-")
        t = self.t
        self.data, self.repo, self.bin = f"{t}/data", f"{t}/repo", f"{t}/bin"
        for d in (self.bin, f"{self.repo}/bench/durability", f"{self.data}/dc1-b2-snc/report",
                  f"{self.data}/dc1-b2-snc/run018-recover-1/mnt", f"{self.data}/dc1-b2-snc/run019-recover-2"):
            os.makedirs(d)
        for name, body in (("cmake", "exit 0"), ("sudo", 'echo "(root) NOPASSWD: ALL"')):
            open(f"{self.bin}/{name}", "w").write(f"#!/bin/sh\n{body}\n")
            os.chmod(f"{self.bin}/{name}", 0o755)
        for f, body in (("bench/b2.py", STUB_B2), ("bench/b2_snc.py", STUB_SNC), ("bench/b2_recover.py", STUB_RECOVER),
                        ("bench/durability/snc.py", "old = 1\n"), ("bench/root_prep.sh", "")):
            open(f"{self.repo}/{f}", "w").write(body)
        os.makedirs(f"{self.repo}/build")
        open(f"{self.repo}/build/CMakeCache.txt", "w").close()
        open(f"{self.repo}/.gitignore", "w").write("build/\n")
        self.git("init", "-q", "-b", "main")
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "original")
        self.original = self.git("rev-parse", "HEAD").strip()
        open(f"{self.repo}/bench/durability/snc.py", "w").write("new = 1\n")
        self.git("commit", "-q", "-am", "judge fix")
        subprocess.run(["git", "clone", "-q", "--bare", self.repo, f"{t}/origin.git"], check=True)
        self.git("remote", "add", "origin", f"{t}/origin.git")
        self.git("fetch", "-q", "origin")
        o = f"{self.data}/dc1-b2-snc"
        open(f"{o}/runs.jsonl", "w").write("".join(json.dumps({"kind": "confirm", "n": i}) + "\n" for i in range(19)))
        open(f"{o}/report/status.txt", "w").write("status\n")
        open(f"{o}/run018-recover-1/mnt/wal", "w").write("w\n")
        open(f"{o}/run019-recover-2/a.txt", "w").write("a\n")
        ident = {"commit": self.original, "changed since freeze": [], "dirty": False, "profile A": ["--x"],
                 "snc_server sha256": "s", "net_bench sha256": "n", "bench/b2.py": "b", "bench/b2_snc.py": "c",
                 "bench/pilot_plan.json": "p"}
        json.dump(ident, open(f"{o}/report/identity-20261206T011411.json", "w"))
        self.ident = dict(ident, commit="head")
        for f in ("host.txt", "idle.txt"):
            open(f"{self.data}/dc1-b2-snc-recover-s20261206T0500.{f}", "w").write(f + "\n")
        self.env = dict(os.environ, PATH=f"{self.bin}:{os.environ['PATH']}", CARD_IDENTITY=f"{t}/ident.json")
        self.set_identity()

    def git(self, *a):
        return subprocess.run(["git", "-C", self.repo, "-c", "user.name=t", "-c", "user.email=t@t", *a],
                              capture_output=True, text=True, check=True).stdout

    def set_identity(self, **kw):
        json.dump(dict(self.ident, **kw), open(f"{self.t}/ident.json", "w"))

    def run(self, step, i=0, **env):
        text = blocks()[step][i].replace("/srv/snc-data", self.data).replace("sleep 300", "sleep 2") \
            .replace("sleep 10", "sleep 0").replace("taskset -c 2,4,6,8,10,12,14,16 ", "")
        p = subprocess.run(["bash", "-c", text], cwd=self.repo, capture_output=True, text=True,
                           env=dict(self.env, **env), timeout=120)
        return p.returncode, p.stdout + p.stderr

    def r(self, *f):
        return os.path.join(self.data, "dc1-b2-snc-recover", *f)

    def remote_branch(self):
        return subprocess.run(["git", "-C", f"{self.t}/origin.git", "rev-parse", "--verify", "-q",
                               "refs/heads/r640-dc1-b2-snc-recover"], capture_output=True, text=True).stdout.strip()

    def close(self):
        shutil.rmtree(self.t)


def through(box, step, **env):
    """Steps 3 up to and including step, each must succeed."""
    for s in range(3, step + 1):
        rc, out = box.run(s, **env)
        assert rc == 0, f"step {s}: {out}"
    return out


CASES = []


def case(f):
    CASES.append(f)
    return f


@case
def happy_path_publishes_a_verified_archive(b):
    out = through(b, 8)
    head = b.remote_branch()
    tree = subprocess.run(["git", "-C", f"{b.t}/origin.git", "ls-tree", "-r", "--name-only", head],
                          capture_output=True, text=True).stdout
    return (f"PUSHED r640-dc1-b2-snc-recover {head}" in out and "a1.acks.xz.00" in tree
            and "a1.load.txt" in tree and not os.path.exists(b.r("a2")))


@case
def identity_mismatch_stops_step3_and_step4(b):
    b.set_identity(**{"snc_server sha256": "other"})
    rc, out = b.run(3)
    rc4, out4 = b.run(4)
    return rc == 1 and "STOP: identity differs" in out and not os.path.exists(b.r("step3.ok")) \
        and rc4 == 1 and not os.path.exists(b.r("a1"))


@case
def identity_script_failure_stops_step3(b):
    rc, out = b.run(3, CARD_IDENTITY_RC="1")
    return rc == 1 and "STOP: identity check failed" in out and not os.path.exists(b.r("step3.ok"))


@case
def unexpected_source_change_stops_step3(b):
    open(f"{b.repo}/bench/b2.py", "a").write("# changed\n")
    b.git("commit", "-q", "-am", "unexpected")
    rc, out = b.run(3)
    return rc == 1 and "bench/b2.py" in out and not os.path.exists(b.r("step3.ok"))


@case
def bad_aim_launches_nothing(b):
    through(b, 3)
    rc, out = b.run(4, CARD_AIM_FAIL="1")
    return rc == 1 and "STOP: aim" in out and not os.path.exists(b.r("a1")) and not os.path.exists(b.r("a1.txt"))


@case
def valid_attempt1_means_no_attempt2(b):
    through(b, 4)
    rc, out = b.run(5)
    return rc == 0 and "no attempt 2" in out and not os.path.exists(b.r("a2"))


@case
def invalid_attempt1_launches_attempt2(b):
    through(b, 4, CARD_RECOVER_RC="2")
    rc, out = b.run(5)
    return rc == 0 and "attempt 1 invalid; aim 0.38" in out and os.path.exists(b.r("a2.txt"))


@case
def attempt2_dir_failure_launches_nothing(b):
    through(b, 4, CARD_RECOVER_RC="2")
    os.makedirs(b.r("a2"))
    rc, out = b.run(5)
    return rc == 1 and "a2 exists" in out and not os.path.exists(b.r("a2.txt"))


@case
def attempt2_aim_failure_launches_nothing(b):
    through(b, 4, CARD_RECOVER_RC="2")
    rc, out = b.run(5, CARD_AIM_FAIL="1")
    return rc == 1 and "STOP: aim" in out and not os.path.exists(b.r("a2"))


@case
def attempt2_waits_for_attempt1(b):
    through(b, 3)
    os.makedirs(b.r("a1"))
    open(b.r("a1.txt"), "w").write("load running\n")
    rc, out = b.run(5)
    return rc == 1 and "has not ended" in out and not os.path.exists(b.r("a2"))


@case
def changed_original_blocks_publication(b):
    through(b, 5)
    open(f"{b.data}/dc1-b2-snc/runs.jsonl", "a").write("{}\n")
    rc, out = b.run(6)
    rc8, out8 = b.run(8)
    return rc == 1 and "ORIGINAL CHANGED" in out and not os.path.exists(b.r("step6.ok")) \
        and rc8 == 1 and "nothing is published" in out8 and not b.remote_branch()


@case
def added_original_file_blocks_publication(b):
    through(b, 5)
    open(f"{b.data}/dc1-b2-snc/report/new.txt", "w").write("x\n")
    rc, out = b.run(6)
    return rc == 1 and "ORIGINAL CHANGED" in out and not os.path.exists(b.r("step6.ok"))


@case
def failed_push_is_reported_and_evidence_kept(b):
    through(b, 6)
    b.git("remote", "set-url", "origin", f"{b.t}/missing.git")
    rc, out = b.run(8)
    return rc == 1 and "STOP:" in out and "PUSHED" not in out and os.path.exists(b.r("a1", "acks")) \
        and b.git("rev-parse", "--abbrev-ref", "HEAD").strip() == "main"


@case
def corrupt_archive_is_not_published(b):
    through(b, 6)
    os.makedirs(f"{b.bin}/x")
    open(f"{b.bin}/x/xz", "w").write('#!/bin/sh\nif [ "$1" = -dc ]; then /usr/bin/xz -dc | head -c 100; '
                                      'else /usr/bin/xz "$@"; fi\n')
    os.chmod(f"{b.bin}/x/xz", 0o755)
    rc, out = b.run(8, PATH=f"{b.bin}/x:{b.env['PATH']}")
    return rc == 1 and "archive does not match" in out and not b.remote_branch()


def main():
    good = True
    for c in CASES:
        b = Box()
        try:
            ok = bool(c(b))
        except AssertionError as e:
            ok = False
            print(f"     {e}")
        finally:
            subprocess.run(["pkill", "-f", f"bench/b2_recover.py snc {b.t}"], capture_output=True)
            b.close()
        print("ok  " if ok else "FAIL", c.__name__.replace("_", " "))
        good &= ok
    return 0 if good else 1


if __name__ == "__main__":
    sys.exit(main())
