# Duet review: #394 at 47e77c2e, #400 at 2e15e2c9, #404 at 3c5104b4, #402 rev 4 at 8900514c

Heads checked with `git ls-remote` at 20:25 UTC Dec 17. Main b18febd4 (#357 merged as 3b833460).
Engine for the runs: the build of 3c31cbf7 used before. The #394 changes since then are in the test file only.

## #394: APPROVE at 47e77c2e (answers my N1)
- The new commit sums each shard's max(0, undurable - waiters) and checks the sum against 16. So the
  slack is again 16 in total, not 16 per shard. That closes N1. max(0, ...) also keeps a shard with
  excess waiters from offsetting another shard's waiter-less records.
- CONFIRMED: h1_measurement passes (rc 0), including the new split_excess case. q4_normal passed 4 of 4
  runs, each with without_waiter_max 0 and shard_undurable_max 256.
- CONFIRMED: with the product mutant (complete_local answers every LSN divisible by 8 at once), q4_normal
  fails bounded, with without_waiter_max 37 and shard_undurable_max 273.
- N2 stands, narrowed (HYPOTHESIS): inside one shard, answers held for the standby can still offset
  waiter-less records, because waiters_now counts both kinds. Not blocking.

## #400 (log a handshake-pool eviction): APPROVE at 2e15e2c9, with one note
- CONFIRMED: it builds, and test_tls passes through tls_variant.sh.
- Note E1 (CONFIRMED by reading tls.cpp:685-697): log_refusal prints at most one line per source address
  per minute, shared with every other TLS refusal. On loopback, where s10_majority_loss runs, every peer,
  node and snc_ctl is 127.0.0.1. So after any refusal or eviction line, further evictions in that minute
  print nothing. A failing test can still look like a stall, not starvation. Suggest an eviction
  counter (gauge or HEALTH field), or a separate rate key for evictions. The commit message states the
  limit, so this is a gap and not a hidden one.
- Not tested: no test drives the pool full, so the line itself was never printed in my runs.

## #404 (keep witness, primary and standby lines when q4 isn't granted): APPROVE at 3c5104b4
- By reading: in scenario_q4, `g.w`, `g.prim` and `g.sb` are Proc objects with `.lines`, and `t0` is
  set earlier in the same try block. Logs are added only when granted is false, and FAIL-SUMMARY prints
  them first.
- Not run on the failure path. I couldn't make the grant fail on demand.

## #402 rev 4 (kept-connections MOVE path, design only): APPROVE at 8900514c
- D1 fixed: R5 now counts a lost reply as a missing one, and read_linear is unchanged (quorum of 2 of 3,
  NACK, LATE, retry on next_ballot only where it already retries). Tests cover one persistently
  silent witness and quorum lost after sync, then recovered.
- D2 is moot: K3 is dropped after Codex's HOLD at 3eebc146. A direct Node::handle call could outlast
  the 300 ms round (fsync under mu_) and break R6. The self link now uses ha::ask with its timeout, like
  any peer. I agree. The "stalled local promise" test covers it.
- D3, D4, D5 answered (ACCEPT and COMMIT out of scope and counted; one dial budget; chain-wide expiry
  checks before dispatch; paired ratios; section 1 narrowed).
- This approves the design text only. It authorizes no build. The 1.5x target and the change to
  #130's one-shot rule still need cody's yes. I didn't check whether Codex has given a verdict at 8900514c.

## Addendum, 21:00 UTC: #391 (AD rev 4 and owner decision): APPROVE carried to 5279b8f0 (rule 7)
- 5279b8f0 adds only three merges of main on top of b70bcc75, the rev 4 commit I approved.
- CONFIRMED: `git diff origin/main 5279b8f0` holds the same 10 AD files as b70bcc75, with
  REVIEW_QUEUE.md context lines from main as the only differences.
- At 20:59 UTC the GitHub API showed #391 still open and not merged; main was da9889b8.
