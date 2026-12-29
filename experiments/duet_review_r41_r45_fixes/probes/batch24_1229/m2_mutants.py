#!/usr/bin/env python3
"""Duet 837b mutants of a450e861's new check (else as m1). Duet 837 mutants: each is applied to a clean copy of the PR's rust/ (worktree MUT), then cargo test --release (all
tests) and the faults build's ckpt_kill and init_crash. Prints the failing tests of each. Usage: m1_mutants.py MUT TARGET"""
import re, subprocess, sys

MUT, TARGET = sys.argv[1], sys.argv[2]
R = f"{MUT}/rust"
LOOP = """    for e in fs::read_dir(&all)? {
        let name = e?.file_name();
        let seq = name.to_str().and_then(|n| u64::from_str_radix(n, 16).ok());
        if seq.is_some_and(|q| q < at.seq && dir_of(dir, q) == all.join(&name)) {
            // One that stays is tried again next time.
            let _ = fault("ckpt-remove").and_then(|_| fs::remove_dir_all(all.join(name)));
        }
    }
"""
SB = """    sb.active_ckpt = at.seq;
    space::write(dir, sb)?;
"""
MUTANTS = {
    "N1 new check removed": ("src/shard.rs", "if end.next_lsn <= reaches {", "if false && end.next_lsn <= reaches {"),
    "N2 images ignored (start floor only)": ("src/shard.rs", "let reaches = reaches.max(from - 1);", "let reaches = from - 1;"),
    "N3 start floor ignored (images only)": ("src/shard.rs", "let reaches = reaches.max(from - 1);", "let reaches = reaches.max(0);"),
    "N4 off by one (< for <=)": ("src/shard.rs", "if end.next_lsn <= reaches {", "if end.next_lsn < reaches {"),
}


def run(cmd):
    p = subprocess.run(cmd, cwd=R, capture_output=True, text=True, env={**__import__("os").environ, "CARGO_TARGET_DIR": TARGET})
    out = p.stdout + p.stderr
    if "could not compile" in out or "error[" in out:
        return ["BUILD FAILED"]
    return sorted(set(re.findall(r"^test (\S+) \.\.\. FAILED", out, re.M)))


only = sys.argv[3:]
for name, (f, a, b) in MUTANTS.items():
    if only and not any(o in name for o in only):
        continue
    path = f"{R}/{f}"
    orig = open(path).read()
    assert orig.count(a) == 1, (name, orig.count(a))
    open(path, "w").write(orig.replace(a, b))
    try:
        fails = run(["cargo", "test", "--release", "--no-fail-fast", "-j2"])
        fails += run(["cargo", "test", "--release", "--no-fail-fast", "-j2", "--features", "faults", "--test", "ckpt_kill", "--test", "init_crash"])
    finally:
        open(path, "w").write(orig)
    print(f"{name}: {'CAUGHT by ' + ', '.join(fails) if fails else 'NOT CAUGHT'}", flush=True)
