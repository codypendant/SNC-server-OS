#!/usr/bin/env python3
"""Duet mutants of #791's Rust code. For each: apply one string replacement in /tmp/duet791/w791/rust, build,
run the named tests, record caught/survived, restore with git checkout. Usage: mut791.py [NAME...]"""
import os
import subprocess
import sys

W = "/tmp/duet791/w791"
R = f"{W}/rust"
B = "/tmp/duet791/b791"
OUT = "/tmp/duet791/out/probes"
ENV = dict(os.environ, CARGO_TARGET_DIR="/tmp/duet791/tm", CARGO_BUILD_JOBS="2", TMPDIR="/tmp/duet791/tmp",
           SNC_CXX_SERVER=f"{B}/snc_server")
WORKER = "src/bin/snc_rs_server/worker.rs"


def diff_test(name):
    return ["cargo", "test", "--release", "--test", "differential", name, "--", "--ignored", "--exact"]


CLI = ["python3", f"{W}/tests/run_on_engine.py", B, "/tmp/duet791/tm/release/snc_rs_server", "test_server_cli.py"]
ORDER = diff_test("waiting_answers_leave_in_log_order_as_in_the_cxx_engine")
MISB = diff_test("clients_that_misbehave_are_treated_as_by_the_cxx_engine")
REFUSE = diff_test("refusals_are_counted_as_the_cxx_engine_counts_them")
ADMIN = diff_test("the_admin_port_answers_as_the_cxx_engine")

MUTANTS = {
    "m1_spare_none": ("src/wal.rs", "spare: Some(Batch::new()),", "spare: None,",
                      [["cargo", "test", "--release", "--lib", "a_buffer_on_its_way"], REFUSE, ADMIN]),
    "m2_no_fence_in_start": ("src/shard.rs",
                             "node::fence_wait(dir, cfg.io_fence_wait, cfg.io_fence_adopt)?; // a damaged record",
                             "// node::fence_wait(dir, cfg.io_fence_wait, cfg.io_fence_adopt)?; // a damaged record",
                             [["cargo", "test", "--release"], CLI]),
    "m3_order_reverted": (WORKER, "let at = self.waiting.partition_point(|(_, w)| w.wait_lsn() <= p.wait_lsn());\n"
                                  "                self.waiting.insert(at, (to, p));",
                          "self.waiting.push_back((to, p));", [ORDER]),
    "m4_sorted_but_release_all": (WORKER, "while s.waiting.front().is_some_and(|(_, p)| p.wait_lsn() <= answered) {\n"
                                          "                    let (to, p) = s.waiting.pop_front().unwrap();",
                                  "for (to, p) in take(&mut s.waiting) {", [ORDER, MISB, ["cargo", "test", "--release"]]),
    "m5_partition_lt": (WORKER, "w.wait_lsn() <= p.wait_lsn()", "w.wait_lsn() < p.wait_lsn()", [ORDER]),
    "m6_release_lt": (WORKER, "p.wait_lsn() <= answered", "p.wait_lsn() < answered",
                      [ORDER, ["cargo", "test", "--release"]]),
    "m7_out_hard_16m": ("src/conn.rs", "pub const OUT_HARD: usize = 8 << 20;", "pub const OUT_HARD: usize = 16 << 20;",
                        [MISB]),
    "m8_no_refused_ring": (WORKER, "s.refused_ring += 1;", "s.refused_ring += 0;", [MISB]),
    "m9_out_soft_huge": ("src/conn.rs", "pub const OUT_SOFT: usize = 1 << 20;", "pub const OUT_SOFT: usize = 1 << 40;",
                         [MISB]),
    "m10_get_ignores_generation": ("src/conn.rs", ".filter(|c| c.id == id)", ".filter(|c| c.id.slot() == id.slot())",
                                   [MISB, ["cargo", "test", "--release"]]),
    "m11_window_4m": ("src/wal.rs", "valid_record_after(&buf, end + MAX_FLUSH)",
                      "valid_record_after(&buf, end + 2 * MAX_FLUSH)",
                      [["cargo", "test", "--release", "--test", "recovery"]]),
    "m12_out_hard_4m": ("src/conn.rs", "pub const OUT_HARD: usize = 8 << 20;", "pub const OUT_HARD: usize = 4 << 20;",
                        [MISB]),
    "m9b_out_soft_huge_full": ("src/conn.rs", "pub const OUT_SOFT: usize = 1 << 20;", "pub const OUT_SOFT: usize = 1 << 40;",
                         [["cargo", "test", "--release"], ["cargo", "test", "--release", "--test", "differential", "--", "--ignored"]]),
    "m12b_out_hard_4m_full": ("src/conn.rs", "pub const OUT_HARD: usize = 8 << 20;", "pub const OUT_HARD: usize = 4 << 20;",
                        [["cargo", "test", "--release"], ["cargo", "test", "--release", "--test", "differential", "--", "--ignored"]]),
    "m13_out_hard_2m": ("src/conn.rs", "pub const OUT_HARD: usize = 8 << 20;", "pub const OUT_HARD: usize = 2 << 20;",
                        [MISB, ["cargo", "test", "--release"]]),
}


def run(cmd, log):
    with open(log, "a") as f:
        f.write(f"\n$ {' '.join(cmd)}\n")
        f.flush()
        try:
            return subprocess.run(cmd, cwd=R, env=ENV, stdout=f, stderr=subprocess.STDOUT, timeout=900).returncode
        except subprocess.TimeoutExpired:
            f.write("TIMEOUT 900 s\n")
            return "timeout"


def main():
    names = sys.argv[1:] or list(MUTANTS)
    for name in names:
        path, old, new, tests = MUTANTS[name]
        p = os.path.join(R, path)
        text = open(p).read()
        assert text.count(old) == 1, (name, text.count(old))
        open(p, "w").write(text.replace(old, new))
        log = f"{OUT}/{name}.log"
        open(log, "w").close()
        subprocess.run(["git", "-C", W, "diff"], stdout=open(log, "a"))
        try:
            b = run(["cargo", "build", "--release", "--all-targets"], log)
            results = [(" ".join(t[-4:]), run(t, log)) for t in tests] if b == 0 else [("build", b)]
        finally:
            subprocess.run(["git", "-C", W, "checkout", "--", f"rust/{path}"], check=True)
        caught = any(rc != 0 for _, rc in results)
        print(name, "CAUGHT" if caught else "SURVIVED", results, flush=True)


main()
