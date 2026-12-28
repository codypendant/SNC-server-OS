import os, shutil, subprocess, sys
SRC = "/tmp/duet793/new/tests"
base = open(f"{SRC}/test_xnode_proc.py").read()
LATE = "    return st if st and st[0] > ready[0] and st[1:] == (ready[1], True, ready[3]) else None\n"
M = {
 "M1_reread_for_late_check": (LATE,
   "    if st and st[0] > ready[0] and st[1:] == (ready[1], True, ready[3]):\n"
   "        st = fc.ha_state(c, 1)\n"
   "        return st if st and st[0] > ready[0] and st[1:] == (ready[1], True, ready[3]) else None\n"
   "    return None\n"),
 "M1b_reread_returns_second_read_unchecked": (LATE,
   "    return fc.ha_state(c, 1) if st and st[0] > ready[0] and st[1:] == (ready[1], True, ready[3]) else None\n"),
 "M2_drop_version_newer": (LATE,
   "    return st if st and st[1:] == (ready[1], True, ready[3]) else None\n"),
 "M3_drop_state_match": (LATE,
   "    return st if st and st[0] > ready[0] else None\n"),
 "M4_drop_degraded_only": (LATE,
   "    return st if st and st[0] > ready[0] and st[1] == ready[1] and st[3] == ready[3] else None\n"),
 "M5_return_bool": (LATE,
   "    return bool(st and st[0] > ready[0] and st[1:] == (ready[1], True, ready[3])) or None\n"),
 "M6_promoted_on_any_role": ('    if c.role(4) in ("p", "n"):\n', '    if c.role(4) in ("p", "n", "s"):\n'),
 "M7_ready_state_drop_newer": ("    return st if st and st[0] > after and st[2] is False else None\n",
   "    return st if st and st[2] is False else None\n"),
}
out = []
for name, (a, b) in M.items():
    assert base.count(a) == 1, name
    d = f"/tmp/duet793/mutreads/{name}"
    shutil.copytree(SRC, d)
    open(f"{d}/test_xnode_proc.py", "w").write(base.replace(a, b))
    r = subprocess.run([sys.executable, f"{d}/test_xnode_proc.py", "/tmp/duet793/build", "x7b_reads"],
                       capture_output=True, text=True, timeout=120)
    line = [l for l in r.stdout.splitlines() if l.startswith("{")]
    out.append(f"{name}: rc={r.returncode} {'CAUGHT' if r.returncode else 'NOT CAUGHT'} {line[0] if line else r.stderr[-300:]}")
print("\n".join(out))
