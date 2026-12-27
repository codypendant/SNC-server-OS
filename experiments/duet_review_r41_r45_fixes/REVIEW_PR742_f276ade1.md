# Duet review: PR 742 at `f276ade189de32c0da7280ed90e1d2566ca8b1b3`

"Rust Stage 0c: snc_server's command line, admin port and process-test runner on snc_rs_server". Base: main `3fb53192`.

**Codex verdict at this head:** none. No issue comments on PR 742 when checked (gh api, ~16:55 UTC).

**Verdict: FINDINGS.** The server side does what it says for the cases I ran, and both deliberate breaks I made were
caught. Two claims are wider than what the code checks: the runner's `--all` "so the list cannot go stale", and
"HEALTH and STATUS in C++'s format" with an incomplete list of known differences. Neither is a data-safety defect.

## Ran

- `cargo test --release -j2` in rust/: 56 passed, 0 failed (14 test binaries), including `cli.rs` (2 tests).
- `tests/run_on_engine.py BUILD target/release/snc_rs_server` (passing rows): `test_server_cli` pass,
  `test_lease_blocks t2` pass; summary "46 not yet, 2 pass, 4 starts no server", exit 0.
- `tests/run_on_engine.py BUILD cxx test_server_cli`: pass (C++ engine).
- `--all` over every row on `snc_rs_server`, with a copy of the runner that also prints the refusals it saw
  (`probes/run_on_engine_duet.py`, output `probes/run_all_742.txt`): exit 0, 46 not yet, 2 pass, 4 starts no server.
  Rows where the server printed **no** "is not built yet" refusal: `test_lease_blocks t2b_dir`, `t6` (Rust starts and
  keeps running; the test times out after 60 s waiting for a refusal; run directly), `test_listen_exposure l3_audit`,
  `test_system_objects session`, `test_snc_bench_cli` (fails with `FileNotFoundError: .../snc_bench`, a binary my
  build dir lacked; run directly). `test_lease_witness` showed none in that run while the disk was full (another
  job's files); rerun alone it shows `replication`.
- Fake engine (`probes/broken_engine`: prints an unrelated error, exits 1) with `--all` on test_ckpt_cli,
  test_space_n1, test_lease_blocks, test_server_cli: the two pass rows fail (good); **all 6 waiting rows report
  "not yet: needs ..."**.
- Same command lines on both engines (`probes/cli_742.py`, output `probes/cli_742.txt`, real witness as authority):
  same outcome for `--port 70000`, `--admin-port 70000`, `--admin-port -1`, `--shards 1x`, `--objects 0`,
  `--port abc`, bad `--lease-authority` (`0x10`, `zz`), unknown flag before or after a waiting flag (exit 2 "unknown
  flag --bogus" on both), `SNC_DEBUG=1`, `SNC_HA_KEEP=0`, and `--space-uuid` of another space on an existing
  directory (both start). Differences, each a named exit 3 on Rust: `--shards 0`/`abc`/`2` (several shards),
  `--data-dir ''` (in-memory mode), `--cpus`, `--versions`, `--tls-dir`, `SNC_TRACE=1`, `SNC_CKPT_IO=x`.
  `--data-dir /proc/nonexistent/x`: C++ **aborts (SIGABRT, exit -6)** "mkdir failed"; Rust exits 1. That is a C++
  D4 defect of the same kind as the port-in-use abort the PR reports; not this PR's to fix.
- Admin port, same requests on both: `KEEP`, `HEALTH\r\n`, `STATUS extra`, empty line, a 64 KiB line and a
  64 KiB + 1 line all answer `NO unknown request` on both. `RESOURCES`/`GAUGES`/`AUDIT`: C++ answers, Rust says not
  built (documented). STATUS differs only in `writes_waiting` and `leases=` (documented). **HEALTH on C++ carries
  about 25 more keys** (`stall_ms stall_shard main_ms adm_q adm_q_hw adm_busy adm_half adm_half_hw adm_evicted
  adm_timeouts ckpt ckpt_age_ms ckpt_last_ms ckpt_done ckpt_state ...`); Rust answers 6.
- Mutants (restored; `git status` clean apart from my temporary runner copy, since removed):
  1. `--cpus` removed from `WAITING` in flags.rs: `cli.rs every_cxx_flag_is_built_or_refused_by_name` FAILED
     ("--cpus: Some(2) unknown flag --cpus"). Caught.
  2. STATUS `achievable=local` changed to `remote` in admin.rs: `run_on_engine ... test_server_cli` fail
     (AssertionError on the STATUS dict). Caught.

## Read

- flags.rs, admin.rs, snc_rs_server.rs main, sys.rs (signal mask + sigwait), run_on_engine.py, rust_tests.txt,
  test_server_cli.py, cli.rs, the README additions, C++ `snc_server.cpp` parse of `--port`/`--admin-port`
  (`atoi` then cast), `--space-uuid` (engine.cpp 1017-1023: refused only when there is no superblock), rust.yml change.

## Attack findings

- **F1 (should fix): `--all` does not check why a waiting row fails.** `verdict()` fails a waiting row only if it
  passes or the server refused for a capability the row does not name. A row whose server refused nothing, or that
  failed for any other reason (a crash, a wrong answer, a missing binary), is reported "not yet". Shown with the fake
  engine (6 of 6 waiting rows "not yet") and with `test_snc_bench_cli` (missing `snc_bench`). Five real rows today
  fail with no refusal printed. Suggest: require at least one named refusal, or record for each such row what it
  fails on (e.g. "starts and serves; test waits for a lease-block refusal"), so a new Rust defect cannot hide there.
  The README sentence "so the list cannot go stale" should be narrowed until then.
- **F2 (doc): HEALTH differs more than the README says.** "HEALTH and STATUS in C++'s format" plus the known-
  differences line omit that Rust's HEALTH lacks the stall, admin-queue and checkpoint keys. `test_server_cli` only
  checks a prefix of HEALTH, so this is not caught. Name it in rust/README.md (and the Stage 1/2 rows).
- **F3 (low): `cli.rs` reads SNC_ variables only from snc_server.cpp, engine.cpp and trace.h.** `SNC_HA_KEEP`
  (tools/ha.h) is read by snc_server's HA connections and is taken silently by Rust (run: starts). No behavior gap
  today, because Rust opens no such connection (inferred), but the claim "every SNC_ variable it reads" and the
  "one added later fails here" guard do not cover headers under tools/.
- **F4 (inferred, low):** the lease authority is checked for form and loopback but never contacted; with an
  unreachable `--leases` Rust starts and mints from its counter where the C++ tests expect a refusal (t2b_dir and t6
  time out). This is the documented "not asked yet", restated because the runner shows it only as "not yet".

## Not run

- Clippy, `--features faults` tests, differential seeds, `test_port_auth` with the Rust case, the dm-log-writes and
  C7 jobs, `test_server_cli` under concurrency (the PR's 5 of 96 flake), signal stop during an in-flight commit.
