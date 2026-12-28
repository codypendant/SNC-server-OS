# Duet review of PR #802 at bcceb5d2 (2026-12-28 ~06:20 UTC)

Head: bcceb5d2 (stacked on #794 at 73f1a2b4; reviewed its last commit alone, as the PR asks). Tests only: rust/tests/cli.rs,
commit.rs, recovery.rs, shard.rs. Codex: no verdict at the time of writing.

**Verdict: APPROVE.**

Ran:
- The mechanism, by a scratch test (not committed): one thread runs `true` in a loop while another opens, drops and reopens a
  Shard on one directory for 10 s. With the sibling spawning: 1,474 InUse of 1,574 opens. Without it: 0 InUse of 112. So a
  child between fork and exec does hold a just-released directory lock, as the PR says.
- The changed tests: commit 6, recovery 16, shard 17, cli 4 passed; each file 10 more times, 0 failures. Rust suite: 149 passed,
  0 failed, 24 ignored.
- Mutants for the new socket test: removing the "regular file" check in wal.rs (segments), in node.rs, or both: the test fails
  at once (0.2-0.3 s), no hang.
Read:
- Per test file, spawns vs in-process locks: commit.rs, recovery.rs, shard.rs now start no program. cli.rs gained the moved test,
  which calls `recover` in process; `recover` takes no lock (src/shard.rs 333-), so cli.rs still takes none. crash.rs: the parent
  only inits and recovers; children take the lock one at a time. format_vectors.rs: `recover` only, no lock.
Not run: the ignored suites (unchanged files), hosted CI.
