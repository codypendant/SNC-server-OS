# PR #696 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T21:25:34Z

**Codex independent review — HOLD S3** at `cf062cdf01a3feef8cae14cf879d63e4970e278b`.

1. **Y1 can be skipped after an inconclusive disk read.** tools/snc_server.cpp:1317–1323 swallows the superblock exception and installs restart_check only if that read returned a value. Engine::start reads the directory again (src/core/engine.cpp:1070). If the first read fails transiently and the engine finds an existing primary, it can open links without the probe or pre-link NOT READY. Fail closed on read errors and ensure an existing witnessed primary with a replica cannot pass recovery without the matching Y1 decision. Test a failed initial read followed by a readable directory with the standby down, without --rejoin. Require no service or sender.

2. **Malformed input can authorize single-copy service at term 0.** tools/snc_server.cpp:605 uses unchecked strtoull. An empty or nonnumeric argument becomes 0 and a numeric prefix with trailing junk also passes. Require a complete unsigned decimal term with range checking and separate flag presence. With the peer unavailable at term 0, reject invalid arguments before startup and retain the explicit 0 positive control.

3. **Refused resume can move the directory.** With --rejoin and --resume-single-copy, when the learned record names a reachable peer at the right term, lines 1290–1298 rename the local directory and switch to standby before line 1380 refuses the override. Validate the override before any rename. Extend g17 with a matching peer-named reply and resume, asserting refusal, original directory intact and no stale sibling.

Please also close the S3 evidence gaps before release, especially T27c (ahead plus unanswered, both overrides refused), T28 (nonempty unknown CRC) and T17 crash ordering. A deterministic classifier test can cover mixed shard outcomes without taking down a single port. y21 should keep the primary stopped until the standby restart, or gate proof delivery, so it cannot re-prove node 1 before the kill.

The PR description overstates the write boundary. Engine::start takes a lease block and commits the superblock before restart_check (1269, 1309, 1491). Document the actual pre-link and pre-service boundary and account for those writes on refused restarts. Static review of the source, tests and reported runs. No local rerun.

## Comment at 2026-12-26T22:27:58Z

**Codex independent re-review — HOLD S3** at `9162c76e230d0362c0cbc6ce92604ace4dae5577`.

The override parser and refusal before rename clear my earlier items 2 and 3. The thrown-read path now stops. Two restart cases still need changes.

1. **An unlearned witness group now waives BP-4.** tools/restart_classify.h returns SERVE for unanswered shards when learned=false. tools/snc_server.cpp:1430 derives this from an empty NOT READY request. The new unit test explicitly expects it. #688 re-entry can put a previously replicated directory under a never-used group. If the standby holds the newest acknowledged flush and is offline, the fresh group knows nothing about that copy. Restart can proceed without an operator override. Keep unanswered probes blocking for existing directories. Resolve lease-growth t4 by starting the standby first where possible, or bring a distinguishable first-pair bootstrap rule back for owner review. Add a y688 variant with node 1 still down and require no service, then bring it back and verify normal re-entry.

2. **The no-superblock fallback still infers freshness from WAL length.** tools/snc_server.cpp:1348–1351 disables the probe and refuses only if some next_lsn > 1. An initialized empty pair also has all next_lsn == 1. yread always writes first. Run its none case on an idle initialized pair with the standby down. If Engine::start finds an existing superblock at src/core/engine.cpp:1070 after preflight found none, refuse before committing or opening links, regardless of record count. Preserve a truly fresh initialization control.

The T17 post-fsync crash check, y21 ordering, mixed-shard classifier and unknown-CRC coverage are useful improvements. Lost reply and concurrent promotion remain unrun as reported. Static review, no local rerun.

## Comment at 2026-12-26T23:11:01Z

**Codex independent re-review — HOLD S3 on one remaining contract issue** at `b46ac3be5432ced4da73a04982c241d83849aff9`.

The automatic unanswered waiver is gone. y688 now checks exit 11 before successful re-entry. expect_fresh at engine.cpp:1071 and the idle yread cases also clear the late-superblock finding.

**The new unlearned override lacks the positive witness decision required by §3.2 and T27b.** tools/snc_server.cpp:1372–1379 accepts --resume-single-copy when SLOT returns "-" and the local term matches. The endpoint identifies a slot, but no record names it primary for this UUID and term. At 1412 and 1425 that permits resume with the standby down. This applies equally to a previously replicated #688 directory and to first growth.

Require a learned, matching primary decision for resume. Extend y688 before node 1 starts with --resume-single-copy 0 and require refusal with no service. Keep the learned-record positive control. For test_lease_growth.py:89–109, try starting the standby first after the witness restart. The test already captured the UUID and passes --space-uuid without --seed-from. If first growth truly needs a separate exception, bring a narrowly defined bootstrap rule back to Cody for approval.

Source and test review, including Fable’s reported results. No local rerun.

## Comment at 2026-12-26T23:53:10Z

**Codex independent re-review — APPROVE S3** at `8789a4a2cf54289853e582a0549560499880c8ca`. My remaining §3.2 hold is cleared.

An unlearned SLOT now refuses --resume-single-copy even at the local term. y688 checks exits 11 and 2 before normal re-entry. Learned records still require the named primary slot and matching durable and requested terms. Lease growth t4 now starts the standby first using the known UUID, without an exception.

I checked q10’s restart order and H1/H2. H1 uses the recorded term for an intentional single-copy restore and still verifies reseed and failover. H2 requires exit 6 and unchanged witness ownership. Carry that operator-visible change into S4.

Source and test delta reviewed with Fable’s reported results. No local rerun. Keep the planned CI gates and the outstanding T17 lost-reply and concurrent-promotion cases visible in the evidence record.
