# Duet review: PR #794 at 73f1a2b4

- Head: **moved during the review.** Asked at 3f784625; at the end it is
  73f1a2b45e822deb8af79bb1c06a6e0d6587c3aa (pushed 04:41 UTC), one commit on 3f784625 that changes only
  rust/durability/c7.py. Reviewed: 3f784625's commit in full (runs below) and 73f1a2b4's commit (read and run).
- 9f326e08 (merge, parent of 3f784625): its second parent is #791's head d1a30734; every non-merge commit it brings
  (13) is on main, and every file it changes equals either ce6e25c6's or d1a30734's version. So it brings main (through
  #791's merges of main) and nothing else.
- Codex: no "Codex independent review at" comment on #794 at the end.
- Verdict: **APPROVE 73f1a2b4.** All four findings of Duet's hold at ce6e25c6 are answered and verified on both engines.
  One low test gap (N4 below), not blocking.

## The hold's findings, rerun
- F1: mutants M5 (placement judged every start) and M8 (bind words with "(errno 98)") now fail test_server_cli on Rust
  (one placement line asserted; bind words compared exactly). Killed.
- F2: term 2^64-1 plus wal/x: both engines exit 1 "the superblock's term is not a valid one", nothing changed.
- F3: client port taken, new directory: both print "bind 127.0.0.1:P: Address already in use", directory absent
  (C++ aborts, Rust exits 1, the documented difference).
- F4: HEALTH and STATUS term: 0, 1, 2^64-2, three starts each, 2 shards, dirs by either engine: Rust = C++ = disk; in
  memory both 0 (probes/term2.out).

## Ran (counts)
- cargo fmt --check, clippy -D warnings (default and faults): clean.
- SNC_REQUIRE_DIRECT=1 cargo test --release: 149 passed, 0 failed, 24 ignored. faults: placement 1, init_crash 1,
  server 15, all pass. Ignored: cross_engine 6/6, ring 1/1, differential seeds 1, 2, 3: 10/10 each.
- run_on_engine.py on Rust: 8 pass, 47 not yet, 7 start no server, 0 fail. test_server_cli on C++: pass.
- order2.py: 17 single damages and 81 pairs aimed at the new order (term, no superblock, counter, N2, role,
  standby x wal/x dir or file, stream subdir, unknown file, fifo, wal as file or symlink, s000 symlink, segment
  symlink, damaged header, extra s001): 98 cases, same refusal words, exit and untouched files in 81. The 17 others:
  14 differ only in the errno number of a "not a directory"/"not a regular file or directory" line for wal/ (as the
  PR says); 2 (unknown file in wal/s000, damaged segment header, alone) refuse alike but C++ has rewritten both
  superblocks first and Rust changes nothing (C++ behaviour, not this PR's); 1 (extra empty wal/s001) both start,
  C++ also writing history and spare.tmp. Every pair with term 2^64-1 now gives the same words (wal/ as a file or symlink: errno aside).
- ports2.py (both engines; refusal, exit, files left): client port taken with a new dir, both ports taken, shard 1's
  port taken, client port taken plus term 2^64-1 / zeroed superblocks / --space-uuid / directory is a file / parent
  missing / --cpus x257 / in memory: all "bind ...: Address already in use", nothing made or changed, only
  abort vs exit 1 differs. --audit-dir inside the dir with the client port taken: both exit 2 with the audit words.
  Admin port taken: new dir: both exit 1 with the same words; C++ has also written ckpt/, history and spare.tmp, which
  Rust does not write (pre-existing difference in what a start makes). Admin port taken plus term 2^64-1: both refuse
  for the term, as C++ opens the directory before the admin port.
- Mutants (probes/mutants.out), each with test_server_cli on Rust and cargo test: killed M5, M8, M9 (HEALTH term 0),
  M10 (STATUS term 0), M11 (no stream check after the term), M12 (no stream check without a superblock), M14 (ports
  after the directory), M16 (fence wait lists one level); M13 (fence accepts any entry) only by a hang of
  recovery::a_wal_entry_that_is_not_a_plain_file_or_directory_is_refused (open of a fifo; 900 s timeout).
  **Survived: M15** (N2 judged before the role file).
- 73f1a2b4's c7.py, the six failed-open failpoint cases plus header-write-run, armed and unarmed, on loop-mounted ext4
  with the faults build: 14 of 14 hold (armed opens served=false exit -6; controls served=true). 3f784625's c7.py on
  the same binary: header-write-open and set-len-open armed report served=true, so it fails as the PR comment says.

## Notes (not blocking)
- N1 (test gap) M15 survives: the PR says counter history, role and N2 are now judged in C++'s order, and the binaries
  do agree (order2: "n2 + role_gone" and "standby + n2" both give the role words on both engines), but no test pins
  role before N2. A one-line pair in c9 (N2 plus no role file) would hold it.
- N2 c7.py's launch now waits up to 20 s per try for an answer, in a loop of 800 tries: a server that listens but never
  answers is caught by the job's 30 min limit instead of after about 160 s (inferred from the code; not run).
- N3 M13 is caught only by a hang (a fifo opened for a lock). Pre-existing style; a timeout would make it a failure.
- N4 behaviors.tsv still says rust=no for the five rows the PR completes (carried from the last review; inferred that
  the behavior-list thread updates them).

## Read
3f784625 and 73f1a2b4 diffs; snc_rs_server.rs main; shard.rs start order; node.rs files(); admin.rs HEALTH/STATUS;
snc_server.cpp start order (audit dir before the client bind at 1606, engine, admin port at 1945); c7.py launch and case.

## Not run
recovered-sync and read c7 cases (need device-mapper, absent here); dlw durability job; placement on XFS/btrfs; loom;
hosted CI; --control/--witness/--rejoin starts (not in the Rust Stage 1 slice).
