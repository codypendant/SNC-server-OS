#!/usr/bin/env python3
"""Apply one mutant at a time to /tmp/duet840/mut/rust, run the PR's tests, restore. Prints which tests fail."""
import subprocess, sys, os
R = "/tmp/duet840/mut/rust"
env = dict(os.environ, CARGO_TARGET_DIR="/tmp/duet840/mtarget")
M = {
 "M1 delete before superblock commit": ("src/ckpt.rs", [
   ("    sb.active_ckpt = at.seq;\n    space::write(dir, sb)?;",
    "    let _early: u64 = parts.iter().map(|d| wal::reclaim(dir, d.stream, &sb.uuid, d.start_lsn)).sum::<io::Result<u64>>()?;\n    sb.active_ckpt = at.seq;\n    space::write(dir, sb)?;")]),
 "M2 delete the segment the checkpoint starts in": ("src/wal.rs", [
   ("windows(2).filter(|p| p[1] <= start)", "windows(2).filter(|p| p[0] <= start)")]),
 "M3 no header check of the next segment": ("src/wal.rs", [
   ("        if is_segment(dir, stream, uuid, pair[1])? {\n            if fault(\"reclaim\")",
    "        if true {\n            if fault(\"reclaim\")")]),
 "M4 no dir sync after each deletion": ("src/wal.rs", [
   ("            sync_dir(&stream_dir(dir, stream))?;\n            deleted += 1;", "            deleted += 1;")]),
 "M5 adopt each spare as soon as it is checked": ("src/wal.rs", [
   ("    let all: Vec<_> = streams(dir)?.into_iter().map(named).collect::<io::Result<_>>()?;\n    for (s, first) in all.into_iter().flatten() {",
    "    for s in streams(dir)? {\n        let r: io::Result<Option<(u16, u64)>> = named(s);\n        let Some((s, first)) = r? else { continue };")]),
 "M6 off by one: next may begin at start+1": ("src/wal.rs", [
   ("windows(2).filter(|p| p[1] <= start)", "windows(2).filter(|p| p[1] <= start + 1)")]),
 "M7 spare naming an existing segment adopted (replaces it)": ("src/wal.rs", [
   ("            Ok(_) => Err(damage(format!(\"WAL spare names an existing segment: {}\", to.display()))),",
    "            Ok(_) => Ok(Some(first)),")]),
 "M8 never_served ignores a named spare": ("src/shard.rs", [
   ("wal::named_spare(dir, s, &sb.uuid)?.is_some() || ", "")]),
 "M9 no adoption at start": ("src/shard.rs", [
   ("        wal::adopt_spares(dir, &sb.uuid)?;\n", "")]),
 "M10 reclaim ignores stray check: deletes up to start regardless of next (p[0] < start)": ("src/wal.rs", [
   ("windows(2).filter(|p| p[1] <= start)", "windows(2).filter(|p| p[0] < start)"),
   ("        if is_segment(dir, stream, uuid, pair[1])? {\n            if fault(\"reclaim\")",
    "        if true {\n            if fault(\"reclaim\")")]),
}

def run(args):
    p = subprocess.run(args, cwd=R, env=env, capture_output=True, text=True)
    out = p.stdout + p.stderr
    fails = [l.split()[1] for l in out.splitlines() if l.startswith("test ") and l.endswith("FAILED")]
    if "error[" in out or "could not compile" in out:
        return ["COMPILE ERROR"] + [l for l in out.splitlines() if "error" in l][:5]
    return fails

which = sys.argv[1:] or list(M)
for name in M:
    if not any(name.startswith(w) for w in which):
        continue
    f, subs = M[name]
    path = os.path.join(R, f)
    orig = open(path).read()
    s = orig
    for a, b in subs:
        assert s.count(a) == 1, (name, a)
        s = s.replace(a, b)
    open(path, "w").write(s)
    try:
        a = run(["cargo", "test", "--release", "-j2", "--no-fail-fast", "--test", "checkpoint", "--test", "recovery",
                 "--test", "end_of_log", "--test", "shard", "--test", "shards", "--test", "crash", "--test", "duet_probe"])
        b = run(["cargo", "test", "--release", "-j2", "--no-fail-fast", "--features", "faults", "--test", "ckpt_kill",
                 "--test", "init_crash"])
        print(f"{name}: default={a} faults={b}", flush=True)
    finally:
        open(path, "w").write(orig)
