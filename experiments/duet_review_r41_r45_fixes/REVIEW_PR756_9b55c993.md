# Duet review: PR #756 "Rust witness 3: readiness, SLOT, failover and trace lines"

- Head: **`9b55c993ee67db2ece462f1c2fb9c5dfe486247e`** at the final recheck (stacked on #755's branch). Reviewed in depth at `8f5f5a3f`; 9b55c993 = main merged in (incl. #739, #741) plus one commit that changes only `rust/tests/witness.rs` (the highest-term test now runs on both witnesses) and two README lines. `src/`, `include/`, `tools/` at 9b55c993 are identical to main `46859781`.
- Codex status: Codex APPROVE at `d1c2502f` (static, "No local rerun"). **No Codex verdict at ebe3cb15, 8f5f5a3f or 9b55c993.** Changes since d1c2502f: ebe3cb15 (listen backlog 16 for idle-connection floods, workflow builds `net_bench`/`snc_load`, review answers), 8f5f5a3f (merge of #755's branch), 9b55c993 (main merge + test). Fresh-Claude reviewers approved ebe3cb15 and 9b55c993.
- Duet verdict: **APPROVE at 9b55c993.** No blocker found.

## Ran

At 8f5f5a3f (C++ = old main, before #739):
- `SNC_CXX_WITNESS=... cargo test --release --test witness -- --ignored`, seeds 1-3: 7/7 x 3.
- The workflow's process suites, with build-one/build-two/build-rs, in a private network namespace: paxos_ballots, witness_hardening (x3 builds); lease_blocks, lease_witness, refound_state, sync_readiness, fail_closed, two_copy, health, ready_order, restart_yield, promote_guard, proven, async_failover, witness, primary_lease (x build-two, build-rs); `test_cluster` build-one/build-two; `test_migrate` build-two: **all rc 0** (41 runs). A first attempt without a namespace failed `fail_closed` x2 and `refound_state` n2 with "Address already in use" / no HEALTH reply; all passed when rerun in the namespace, and n2 passed alone on pure C++. Judged port collisions with other work on this machine, not the PR.

At 9b55c993 (C++ rebuilt from main 46859781, which has #739):
- cargo witness suite, seeds 1-3: 7/7 x 3; `promotion_refuses_the_highest_term_and_a_contradiction` passes against main's C++ and **fails against pre-#739 C++** (term 2^64-1 decided), as the author says.
- promote_guard (g20 included), proven, async_failover, witness, lease_witness, refound_state, restart_yield, ready_order x build-two/build-rs: 16/16 rc 0; `build-one/test_cluster` ok.
- My probe (`probes/probe_ceiling_cxx.diff`): the same five ceiling/contradiction cases with only a C++ witness. Main's C++ matched Rust on all three term cases; it differs only on `proven=0 proven=1` (C++ takes the last field), which the README states.

Mutants (in a separate worktree, restored):

| Mutant | Result |
|---|---|
| Remove the `< u64::MAX` bound on the promoted term | **caught**: `promotion_refuses_...` decides term 2^64-1 |
| Drop the `not ready since v=` check (a READY after a later NOT READY is accepted) | **caught**: `readiness_is_decided_alike` seed 1 step 8 |

## Read

`ha.rs` (whole), `serve.rs`/`paxos.rs`/`net.rs`/`trace.rs` deltas; C++ `watch()` promotion (`tools/snc_witness.cpp` ~1145-1210), `trace::emit`, `ha::verb_of`.

- Term ceiling equals C++ #739: C++ refuses `base.term >= 2^64-2`; Rust refuses when `st.term + 1` is not `< 2^64-1`, the same set; same text "no term is left after this one".
- Trace lines have C++'s shape (`T <ns> <pid> event k=v`), same event names and fields.

## Findings (none blocking)

1. (low) `trace::verb` does not cut the verb to 40 bytes as C++ `verb_of` does. No witness request has a first word that long, so no line differs today. Read only.
2. (low) `witness_ask ... reply=` cuts at 60 characters after lossy UTF-8; C++ cuts at 60 bytes. Same for ASCII replies. Read only.
3. (low) A promotion whose adopted value is the same body as this witness's own proposal sets `ours`; two witnesses can then both log "standby promoted". Log text only; C++ has the same pattern. Read only.
4. (process) Until #755 merges, this PR's diff on GitHub also shows main's changes; its base branch lacks #739/#741.

## Not run

- The GitHub `rust witness` job; sync_readiness, fail_closed, two_copy, health, primary_lease and `test_migrate` were run at 8f5f5a3f, not re-run at 9b55c993 (the Rust code is the same; the C++ node changed with #739).
- No TLS, no flood of idle connections by me (the author's reviewer ran floods), no multi-hour runs.
