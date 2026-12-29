#!/usr/bin/env python3
"""Duet 834 probe: mutants of rust/src/wal.rs at the PR head; each is built and run against the PR's tests.
Usage: mutants.py WORKTREE XENGINE OUT"""
import os, re, subprocess, sys

WT, XENGINE, OUT = sys.argv[1:4]
WAL = f"{WT}/rust/src/wal.rs"
orig = open(WAL).read()


def sub(s, a, b):
    assert a in s, a[:60]
    return s.replace(a, b, 1)


def m_no_rule_c(s):
    return sub(s, "if let Some((at, _)) = ours.next() {", "if let Some((at, _)) = ours.next().filter(|_| false) {")


def m_no_second_frame(s):
    return sub(s, "let more = ours.next().map(|(at, _)| at);", "let more: Option<usize> = None;")


def m_only_second_frame(s):
    return sub(s, "more.or_else(|| Some(after + buf[after..].iter().position(|&b| b != 0)?))", "more.or_else(|| None.map(|x: usize| x + after))")


def m_logical_end(s):
    # closing-frame search from where the dropped group began, with its LSNs not counted (Codex's point undone)
    s = sub(s, "        let mut group = Vec::new();\n", "        let mut group = Vec::new();\n        let mut gstart = 0usize;\n")
    s = sub(s, "                let last = !r.group_next;\n", "                if group.is_empty() { gstart = off - len; }\n                let last = !r.group_next;\n")
    s = sub(s, "        let mut ours = frames(off).filter(|(_, f)| f.first <= expected && expected <= f.last);",
            "        let (coff, cexp) = if group.is_empty() { (off, expected) } else { (gstart, expected - group.len() as u64) };\n"
            "        let mut ours = frames(coff).filter(|(_, f)| f.first <= cexp && cexp <= f.last);")
    return s


def m_search_from_block(s):
    return sub(s, "let mut ours = frames(off).filter(", "let mut ours = frames(BLOCK).filter(")


def m_partial_group(s):
    # deliver every record as it is read: a cut-off group is applied in part
    s = sub(s, "                let last = !r.group_next;\n                group.push(r);\n                if last {",
            "                let last = !r.group_next;\n                max_lease = max_lease.max(r.id.lease());\n                f(&r);\n                group.push(r);\n                if last {")
    s = sub(s, "                    for r in group.drain(..) {\n                        max_lease = max_lease.max(r.id.lease());\n                        f(&r);\n                    }",
            "                    group.clear();")
    return s


def m_no_hole(s):
    return sub(s, "            hole = r.lsn;", "            let _ = r; hole = 0;")


def m_writer_splits(s):
    return sub(s, "if self.active.len + size + group_rest > MAX_FLUSH - 2 * FRAME {", "if self.active.len + size > MAX_FLUSH - 2 * FRAME {")


NODE = f"{WT}/rust/src/node.rs"
node_orig = open(NODE).read()


def m_lost_file_keeps_id(s):
    open(NODE, "w").write(sub(node_orig, "if lost.is_some() || dropped.is_some()", "if dropped.is_some()"))
    return s


MUTANTS = [m_no_rule_c, m_no_second_frame, m_only_second_frame, m_logical_end, m_search_from_block, m_partial_group,
           m_no_hole, m_writer_splits, m_lost_file_keeps_id]
TESTS = [["--lib"], ["--test", "end_of_log"], ["--test", "recovery"], ["--test", "format_vectors"], ["--test", "server"]]
env = dict(os.environ, CARGO_TARGET_DIR="/tmp/duet834/mut_target", TMPDIR="/tmp/duet834/tmp")
with open(OUT, "w") as out:
    for m in MUTANTS:
        open(NODE, "w").write(node_orig)
        open(WAL, "w").write(m(orig))
        res = []
        for t in TESTS:
            r = subprocess.run(["cargo", "test", "--release", "-j2", *t], cwd=f"{WT}/rust", env=env, capture_output=True, text=True)
            fails = re.findall(r"^test (\S+) \.\.\. FAILED", r.stdout, re.M)
            res.append(f"{t[-1]}:{'pass' if r.returncode == 0 else 'FAIL(' + ','.join(fails) + ')'}"
                       + ("" if r.returncode == 0 or fails else " BUILD/OTHER " + r.stderr[-300:].replace('\n', ' ')))
        r = subprocess.run(["cargo", "test", "--release", "-j2", "--test", "cross_engine", "--", "--ignored"], cwd=f"{WT}/rust",
                           env=dict(env, SNC_CXX_XENGINE=XENGINE), capture_output=True, text=True)
        fails = re.findall(r"^test (\S+) \.\.\. FAILED", r.stdout, re.M)
        res.append(f"cross_engine:{'pass' if r.returncode == 0 else 'FAIL(' + ','.join(fails) + ')'}")
        caught = any("FAIL" in x for x in res)
        line = f"{m.__name__}: {'CAUGHT' if caught else 'NOT CAUGHT'} | " + " ".join(res)
        print(line, flush=True)
        out.write(line + "\n")
        out.flush()
open(WAL, "w").write(orig)
open(NODE, "w").write(node_orig)
