# PR 775 refused starts. Verdict: FINDINGS at 1d588c7f (tested at 78235977; slice unchanged apart from offsets)
Heads: reviewed code was run at the old heads (774 b2d89559, 775 78235977, 776 460bd8d2, 777 58e72aae). By the end all four had new heads (774 d7c8fb29, 775 1d588c7f, 776 f6f859e1, 777 eaefa6b1), which merge in PR 778 (5fd472cd). I compared each slice diff old vs new: 777 is byte-identical; 774/775/776 differ only in hunk offsets and one test import line. So the results should carry over (inferred, not re-run at new heads).
Codex: no "Codex independent review" comment and no PR reviews on any of the four at either head.
Build: C++ Release (snc_server, snc_witness, snc_ctl, xengine, ring_script) against /home/user/openssl-3.5.10; Rust release at 58e72aae (which contains all four slices).
Common runs (at 58e72aae): cargo test --release SNC_REQUIRE_DIRECT=1: 147 passed, 0 failed, 21 ignored. Differential seeds 1-3: 7/7 each. cross_engine --ignored: 6/6. ring --ignored: 1/1. test_server_cli.py: pass on C++ and pass on Rust (run_on_engine). Not run: clippy, faults-feature tests, loom, dm-log-writes/c7.py durability, placement on XFS/btrfs.
Attack (run, probes/probe_dirs.py, probe_dirs.log, results_all.json): 41 directory and command-line cases. Each engine made its own base (C++ bases hold ckpt/ and history, which Rust refuses). Copies were damaged the same way, and I compared the exit and the last stderr line.
Findings (run):
F1 role is a directory: C++ exits 1 with "this data directory may hold a standby's records..."; Rust aborts with "snc storage: damaged D/role". This slice added that message (node::read is_dir -> damaged).
F2 role is a symlink to a "primary" file: C++ starts; Rust aborts with "snc storage: not a regular file or directory: D/role".
F3 extra empty wal/s001 with --shards 1: C++ aborts with "WAL stream without a shard under an unchanged slot map"; Rust STARTS. Rust starts where C++ refuses, and rust/README does not list it.
F4 wal/s000/spare.tmp holding data: C++ starts; Rust aborts with "spare.tmp holds data". Not listed in the README.
F5 wal is a file or a symlink: same text, but C++ ends "(errno 17)" and Rust "(errno 0)". c9 compares with startswith, so it would not see this.
F6 unfenced directory with no superblocks: C++ refuses with the fence message, Rust with "no valid SNC superblock" (the checks run in another order).
Whether F2-F4 already existed before this slice: not checked (inferred likely for F3/F4). They are still in this PR's claim of "says what C++ says".
Same on both: 19 cases, including io_fence dir/symlink/short, s000 symlink, s1/s0000 names, uppercase segment name, subdirectory in s000, both superblocks missing, bad header, Rust-written dir with standby role or no fence, bad flag, missing value. Documented differences confirmed: data-dir is a file, wal missing, shard count, lost+found plus junk.
Mutants: Storage refusal exits 1 instead of aborting: caught (c9). role-as-dir read as missing (the C++-matching behaviour): NOT caught, because c9 covers neither role-dir nor io_fence-dir.
Not run: 2,800-frame request-form comparison re-run alone (it ran inside differential), c7.py, the OOM claim.
