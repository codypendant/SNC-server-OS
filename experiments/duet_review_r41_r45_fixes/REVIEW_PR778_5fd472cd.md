# Duet review of PR #778 (AFR-R-62 build) at `5fd472cd`

- **Head reviewed:** `5fd472cdb9933d3538c1a7f0dc88292f5f0abf35`. When I started, the head was `5be02394`. During the review it moved to
  `5fd472cd`, which merges #767's head `a94b9860` (main at `90ac48f8`) into `5be02394`. I compared the PR's own diff against its
  base at both heads: it is the same (20 files, +784 / -44). The only difference is context lines in SNC_GUARANTEES rows that came
  from main. In C++, the merge brings only `tools/snc_server.cpp` (AFR-R-59) and CMake test entries. Rechecked with `gh api` at the end: still `5fd472cd`.
- **Codex:** APPROVE at `5be02394` (issue comment, 21:55 UTC), static review with no rerun, and one follow-up: run the exact "mark
  only on acceptance" mutant. Fable answered that it ran that mutant and it was caught, and later carried the approval to
  `5fd472cd` under rule 7. Codex has posted no verdict of its own at `5fd472cd`.
- **Verdict: APPROVE at `5fd472cd`.** No blockers. There are three notes, none of which blocks a merge (N1-N3 below).

## Ran (FACT-RUN, this machine, Release build, worktree `/tmp/duet778/src`)

At `5be02394`:
- `test_late_copy`: OK. `test_resend_refusals`, `test_net`, `test_conn_set`, `test_tls`: OK.
- `test_two_copy`, all 23 cases, plain: OK (237 s). `t12` in TLS (`tls_suite.sh`): OK.
- `test_s1_admission` (two `net::Client`s on one session through `debug_use_session`), `test_cluster`, `test_migrate` (67 scenarios),
  `test_lease_authority`, `test_standby_term`, `test_request_order`: all OK.
- Python: `test_system_objects`, `test_baseline_move`, `test_ready_order`, `test_sync_readiness`, `test_port_auth_client`
  (OPENSSL35; C4: net_bench session over TLS failover): all OK. In `test_baseline_retry`, every case passes except
  `q1_blocked`, which fails at the PR (2 of 2) **and at base `4523b2eb` (1 of 1)** in the same way: "failover: no primary
  answered: topology: EAGAIN". So that failure is already there before this PR, not caused by it. `test_system_objects` and the first two
  `test_baseline_retry` cases were run again on a clean binary, because they had overlapped a mutant rebuild. They passed.
- Experiments (local copy, OpenSSL path edited): `late_client.py late` gives a balance of 2 for 2 deposits, and so does `control`. TLS
  `late` also gives 2. `late_refused.py same`: the refused withdrawal's first copy gets "connection closed", balance 1,000,010 (right).
  `late_refused.py standby`: balance 5 (wrong), **as the PR documents** for a raw client that ignores the probe. `net::Client` does
  not send there (below).
- Mutants: 10, each with the source restored and rebuilt afterwards. All were caught.
  - Removing the comparison: caught by `test_late_copy` and `t12`.
  - Mark never raised: caught by `test_late_copy` and `t12`.
  - **Mark raised only for an accepted request** (raised in `record_session`): caught by `test_late_copy` and `t12`.
  - Answering instead of closing: caught by `test_late_copy` and `t12`.
  - Probe on shard 0 only: caught.
  - `TOPOLOGY` sent as the probe: caught.
  - `EXEC` op 0 sent as the probe: caught.
  - No sweep: caught.
  - Every connection numbered 1: caught.
  - Marks kept on a standby: survived. That is expected, because it is not a safety mutant.
- Probes (`probes/attack.py`, real pair, raw frames), all PASS:
  - **three:** three connections. A resend on c2 is refused `E_APP`, and a second resend on c3 is refused `E_APP`. The late copies
    on c2 and on c1 are each closed. seq 2 on c3 gets OK. The balance is exact.
  - **legit:** a session opened on c1 is used on a newer c2, which works. An unsequenced read on c1 still works. seq 2 on c1 is
    closed. Another session is unaffected.
  - **inflight:** one connection carries sessions S1 and S2. A pipelined S2 deposit is applied, and its answer is lost when S1's
    late copy closes the connection. S2's resend on a new connection is answered OK from the session.
  - **promoted:** after a failover, a connection the promoted node accepted while it was a standby is closed once a connection
    made after the promotion has used the session. The balance is exact.
- `probes/cl_standby`: a real `net::Client` with sessions, against a real pair with `--standby-reads 500`. It accepts the primary
  and refuses the standby ("no primary"). With the TOPOLOGY-probe mutant it **accepts the standby as a primary**. The EXEC op 0
  mutant still refuses it on this unclustered pair.
- At `5fd472cd` after a rebuild: `test_late_copy`, `test_two_copy t11 t12`, `late_client.py late control`,
  `late_refused.py same` and `attack.py` (all four cases) give the same results.

## Read

I read `server.cpp`, `conn_set.cpp`, `shard.cpp` (`newest_connection`, `expire_sessions`, `find_session`, `replay_if_seen`,
`execute`, `remove`, `followups_refuse`) and `client.cpp` (`open`, `ask_role`, `is_primary`, `send`). I also read the tests and
the documentation changes.

- The mark is checked in `on_request` before anything that can refuse a sequenced request. Sequenced requests are never
  forwarded: they get `E_NOT_OWNER`. There is no `E_OVERLOADED` in `ConnSet`.
- There is one `ConnSet` per shard per process, and `accepted` is never reset.
- With TLS, a connection is numbered when its handshake completes. The probe's answer proves that the connection was numbered
  before anything sequenced is sent on it.
- A withdrawn primary stays withdrawn until it restarts, so I found no way for a connection to outlive a demotion and then a
  promotion.
- The Rust server refuses every sequenced request with `E_BAD_ARGS`, so the late-copy problem does not arise there yet.

## Notes (none blocks a merge)

- **N1, the behaviour list.** `rust/parity/extract.py` reports 6 more problems at this head than at base `a94b9860` (10 against 4).
  New rows are missing: `status.client.is_primary` and `text.client.no-primary`. Three rows are stale: `status.client.open`,
  `text.client.a-standby` and `text.client.probe`. `contract.client.standby-skipped` has lost its anchor, and that row's behaviour
  changed. No `contract.*` row exists for "a session runs only from its newest connection" (step 3 of `RUST_BEHAVIOR_LIST.md`).
  The CI job only reports for now, so this does not block.
- **N2, a test gap.** The probe mutants (`TOPOLOGY`, `EXEC` op 0) are caught only because the Fake server accepts nothing but a
  null `DELETE`. No test runs `net::Client` against a real standby. Design section 6's "Codex's case" (a node restarts as
  standby between connects) is covered only by combining two tests: a Fake for the client's decision and real raw-probe answers.
  My `cl_standby` probe shows the real-standby case holds at this head, and that the TOPOLOGY mutant breaks it.
- **N3, the docs.** Section 8 still says "12 of 12", and that the accepted-only mutant was run as "never raised". Fable promised
  to correct that. RETRIES.md does not say that closing an old connection also drops answers in flight for other sessions on it.
  No client in the repo puts two sessions on one connection (`net::Client` keeps one per link, and the Python helpers open a
  connection per request). So nothing changes for safety, but a third-party client could be surprised.

## Inferred, not run

- Memory: about 60 to 80 bytes per used session for the map entry, which is smaller than the session object itself.
- A third-party relay that opens the node's connection only when it delivers is not covered. The design (section 5) says so.
- Cross-node late copies rely on AFR-R-61 and the primary lease (not run here).

## Not run

- `cost.py` and `net_bench --session` (cost), and `bench/run_retries.py`. The CPUs were shared and these pin cores.
- The cost with many sessions per shard.
- A real network that delays packets, separate machines, the R640.
- The full fast and slow suites. `test_pilot`, the Seastar build, and Rust tests were not run either.
