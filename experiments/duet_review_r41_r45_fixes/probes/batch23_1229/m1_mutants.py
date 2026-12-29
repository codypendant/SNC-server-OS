#!/usr/bin/env python3
"""Duet 837 mutants: each is applied to a clean copy of the PR's rust/ (worktree MUT), then cargo test --release (all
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
    "M1 no digest check": ("src/ckpt.rs", "|| hash(body) != want.digest", ""),
    "M2 no rule E": ("src/shard.rs", "if first.is_none_or(|f| f > from) {", "if false && first.is_none_or(|f| f > from) {"),
    "M3 rule L removes regardless": ("src/shard.rs", "if !agrees {", "if false && !agrees {"),
    "M4a no ckpt/ dir sync before superblock": ("src/ckpt.rs", "    sync_dir(&all)?;\n    sb.active_ckpt", "    sb.active_ckpt"),
    "M4b no part dir sync before manifest": ("src/ckpt.rs", "    sync_dir(&at.path)?;\n", ""),
    "M5 no start_lsn-1 check": ("src/wal.rs", "if expected < from {", "if false && expected < from {"),
    "M6 older checkpoint deleted before superblock": ("src/ckpt.rs", SB + LOOP, LOOP + SB),
    "M7 part sync skipped": ("src/ckpt.rs", 'let r = fault("part-sync").and_then(|_| f.sync_all());', 'let r = fault("part-sync");'),
    "M8 no owner check on images": ("src/shard.rs", "let owned = m.map_or(Ok(()), |m| ckpt::check_owner(r.id, s, m.shards()));", "let owned: Result<(), OpenError> = Ok(());"),
    "M9 no object count check": ("src/ckpt.rs", "if objects == want.objects { Ok(()) } else { differs() }", "Ok(())"),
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
