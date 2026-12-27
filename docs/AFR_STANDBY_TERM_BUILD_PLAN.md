# AFR-R-60 build plan: the standby adopts its primary's term (ST-4)

Status: **BUILT**: T1 is PR 739, T2 is PR 748. ST-4 was given on 2026-12-27 (`docs/handoff/AFR_R60_Build_Go.md`). Design: `docs/AFR_STANDBY_TERM.md` section 6.
Owner record for ST-1 to ST-3: `docs/handoff/AFR_R60_Owner_Decision.md`.

Read against main `497cb7d3` (PR 721 merged, the prerequisite). The lines the plan changes are as the design describes
them there: `Receiver::admit`, `Shard::repl_summary`, `Engine::promote`, the SIGUSR1 guard and the witness proposal.
PR 721 widened the slot check inside `admit` and does not touch the term. The defect is still there: `plain`, `usual` and
`no_witness` gave the same results, one run each, on a build that contains 721 (`edd16597`).

## 1. Slices

Each slice is one PR, reviewed by Codex and Duet at its exact head before cody's merge tap. C++ only.

### T1. Bounds and the authorized term (no change for any valid term)

- `Engine::promote(t)`. Under `control_mu_`, before any side effect: still a standby, at exactly `t - 1`, and `t` valid.
  With witnesses the proof is checked there again unless FORCE waived it. The guard in `snc_server.cpp` passes the `t` it
  checked. Every other caller names its term.
- One predicate for a valid term (below 2^64 - 1), used by the witness proposal **before it adds** (also for a stored
  record that is already at the limit), by `promote`, by a start, by a Hello and by a seed.

T1 comes first because T2 is unsafe without it: an adoption could otherwise change the term between the guard and the
promotion.

### T2. Adoption

- `Receiver::admit`, after every existing check: a newer valid term leaves the Hello pending and asks for an adoption.
  Nothing is answered yet.
- The engine runs the adoption on a thread that is not a shard's, under `control_mu_`, then `seed_->mu` for the commit,
  the order `snc.h` states. It holds an operation permit, so `stop()` waits for it. It re-checks that the node is still
  a standby and the term still newer, writes the superblock once, then tells every shard.
- Each shard, on its own thread: drops a link admitted at a lower term, clears its proof, takes the new term, and only
  then judges its pending Hellos.
- `snc_server` keeps its own copy of the term, set at start and after a promotion, for STATUS, HEALTH and the `PROMOTE`
  check (`std::atomic<u64> term`). It must read the engine's instead, or the witnesses would still see the old one.
- Audit, listed in the PR: every other reader of a standby directory's term (`--rejoin`, restart yield,
  `--resume-single-copy`, `--adopt-role`, the seed header).

### T3. Records

`SYNC_READINESS.md` 3 item 2, `REPLICATION.md` (restore step 4: a directory's term does not say how far its copy got;
"Limits"; upgrade order), AFR-R-60 marked fixed, `STATUS.md`. The runbook correction ST-3 is separate and does not wait.

## 2. Tests

Numbers are those of the design, 6.4. Each new test must fail on the build before its slice, by the assertion it names.

| Slice | Tests |
|---|---|
| T1 | 9 (highest term: witness record unchanged, promotion, start and seed refused); 8 for a stale authorized term, with the term changed by a test hook since nothing adopts yet |
| T2 | 1 (`plain`, `quick`, `usual`, `cleared` promoted with every balance), 2 (`no_witness`: the old primary is fenced), 3, 4, 5, 6, 7, 8 (both orders, by a witness and by FORCE), 9 for a Hello, 10 |
| T2, added | `stop()` while an adoption waits for a checkpoint: it ends, no hang. The TLS suite runs 1 and 2 |

Mutants to catch: those of 6.4, and `snc_server` reporting its own stale copy of the term.

To measure in T2, not a gate: how long a standby's checkpoint delays the link after a failover. If the delay is
noticeable, it is reported before the merge card.

## 3. Upgrade

No cutover: no message or file changes its layout.

1. Witnesses first, one at a time. The bound at the highest term holds only when all of them run the new build.
2. Then the nodes, in either order, by the usual rolling restart. A node on the old build that returns as a plain standby
   keeps the defect until it is upgraded; it harms nothing else.

A rollback to the old build is possible: an adopted term is an ordinary value in the existing field.

## 4. What stays unresolved

- **A wrong, high term spreads.** The standby believes a primary that passes every identity check. Checking the term
  against the witnesses' record would bound it; it is not proposed.
- **Two primaries at one term that already exist** are not repaired, only prevented.
- **The directory's term says less.** A standby that adopted `T` and never caught up is at `T`. T3 states it.
- Not planned in these slices: `--control` clusters, async pairs and several machines beyond what the existing suites
  run. T2 changes the code they share, so their existing tests must pass.

## 5. Decision for the owner

| | Question | Recommendation |
|---|---|---|
| **ST-4** | Build go for T1, T2 and T3 in order, each reviewed by Codex and Duet at its exact head before a merge tap? If test 2, 6 or 8 cannot be made to pass, stop and report | Yes. The prerequisite (721) is merged, and until T2 every plain `--standby` return leaves a pair that cannot fail over |

Codex and Duet: yes, no or defer on ST-4, please.
