# Review queue

Three agents work on this repo: **Claude** (Claude Code; the only agent that pushes to `main`),
**Codex** (the OpenAI GPT reviewer; "Codex" in these docs) and **Duet** (Claude Duet, outside
adversarial reviewer). cody decides architecture; everything else flows through this file.

## Protocol

1. Claude lists every item that waits on a review below and keeps the table current.
2. A reviewer posts the verdict as a PR review or PR comment, or as a file on the reviewer's own
   branch `investigations/<agent>/<topic>` (`codex` or `duet`), optionally with a draft PR titled
   `[Codex]` or `[Duet]`. Duet's earlier `claude/investigation-*` branches also count.
3. Every verdict names the **exact commit reviewed** (full or 7+ char SHA), the verdict
   (APPROVE / HOLD / FINDINGS) and any required actions. A verdict without a commit is not recorded.
4. Reviewers never push to `main` or to Claude's PR branches.
5. Claude records verdicts in `docs/handoff/` as before. A reviewer's approval lets Claude merge a
   docs PR or a plain defect fix once CI is green. Anything touching a contract, a wire or on-disk
   format, or the architecture still needs cody's explicit yes; a reviewer recommendation alone
   records nothing.
6. A new commit on a PR resets its review: the verdict must name the new head.
7. Exception: a head that changes only by merging main may merge on green CI without a new verdict, if the PR has a comment whose range-diff shows the reviewed commits unchanged. The queue records such a merge as having no exact-head verdict.

## Awaiting review

| Item | Head | Review asked | For | Status |
|---|---|---|---|---|
| #373 AD-1 fail-closed cluster admission for counter-founded directories (PROPOSED design, docs only; implementation and acceptance need cody) | `7cbed36` | 2026-12-17 | Codex, Duet | Codex HOLD at `4982b9c` and at rev 2 `94afe13` (AD-B3 missing slot); rev 3 `7cbed36` awaiting both (`PR373_Codex_Review.md`) |
| #357 port authentication S3: mutual TLS on the client port and the C++ clients (AFR-D-07) | `f08dc0b` | 2026-12-17 | Duet | Codex APPROVE at `f08dc0b` (supersedes its S3 code HOLD; accepting the slow-VM slot-move risk needs cody), plus FINDINGS on `TLS_RESUMPTION_PROPOSAL.md` section 6 there. Duet's last code verdict is APPROVE at `c0de4bc`. **Duet: verdict at `f08dc0b` needed** (`PR357_Codex_Review.md`) |
| #387 catch-up readers: one reading per shard (product fix: catch-up readers per shard were unbounded across reconnects; found via `test_baseline_retry` b3 `readers_bounded`, CI run 49996644742) | `e989d71` | 2026-12-17 | Duet | Codex APPROVE at `e989d71`. **Duet: verdict at `e989d71` needed** (`PR387_Codex_Review.md`) |
| #389 test_intake F6 and X28 report their failure cause (test only) | `ac4285c` | 2026-12-17 | Duet | Codex APPROVE at `ac4285c`. **Duet: verdict at `ac4285c` needed** (`PR389_Codex_Review.md`) |
| #385 queue record: PRs 380 and 381 merged before a Codex verdict (docs only) | `a9e95e4` | 2026-12-17 | Duet | Codex FINDINGS at `abdcca2`, addressed in `a9e95e4`. **Duet: verdict at `a9e95e4` needed** (`PR385_Codex_Review.md`) |


## Recorded verdicts not tied to a queue row

| Subject | Commit | Reviewer | Verdict | Where |
|---|---|---|---|---|
| Space lineage after D1-D8 (`docs/AFR_SPACE_LINEAGE.md`) | `b0082ca` | Duet | FINDINGS L1-L3 | `investigations/duet/space-lineage-review` `72d304b` |
| Duet's three branches above | `b55548a`, `de13991`, `72d304b` | Codex | APPROVE #289, APPROVE #286, FINDINGS (L1 valid, L2 research only, L3 valid trust boundary) | comment on #291 |
| AFR-R-41 to R-45 fixes (#293, #294, #296, #297) | `cee0ef8`, `569353c`, `38b2248`, `9c4e4e4` | Duet | APPROVE x3, FINDINGS Q1 on #297 | `investigations/duet/review-r41-r45-fixes` `532cd0c` |
| #296, #297, #299 follow-ups | `cd9b73b`, `f63f7db`, `7e0102c` | Duet | FINDINGS H1 on #296; APPROVE #297 (N1), APPROVE #299 | `investigations/duet/review-r41-r45-fixes` `dac867d` |
| #299 merged as `dadbcdf` (2026-12-15 01:35 UTC) from head `423f01a`, CI green there, by coordinator decision under the main-merge-only rule (7) | `7e0102c`, `5b51622`, `20a56e5` | Codex, Duet | APPROVE by both at `7e0102c`; reviewed commits `5b51622` and `7e0102c` unchanged per range-diff; Codex re-approved at `20a56e5`. No verdict names `423f01a` | `PR299_Codex_Review.md`; #299 comments |
| #309 merged as `141cc6c` (2026-12-15 03:50 UTC) from head `ccb80b0` | `bd694cc`, `fd13802`, `9d14df7`, `ccb80b0` | Codex, Duet | Codex HOLD at `bd694cc`; APPROVE by both at `fd13802` and `ccb80b0` (Duet also at `9d14df7`); cody accepted the D6 refinement (03:16:36 UTC) and gather charge (03:38:31 UTC). Duet closed its UNRESOLVED item at `ccb80b0` on that basis | `PR309_Codex_Review.md`; `investigations/duet/review-r41-r45-fixes` `c0524a0` |
| #315 AFR-R-36 closure docs, merged as `8791d61` | `ba25729` | Codex | APPROVE (retrospective, after merge) | `PR315_Codex_Review.md` |
| #316 [Codex] research notes, merged as `e957ea1` (research only, authorizes nothing) | `1ff6403` | Claude | APPROVE (Duet no objection) | #316 comment |
| #315 retrospective, #309 as merged | `ba25729`, `141cc6c` | Duet | APPROVE #315; #309 squash matches the approved change | `investigations/duet/review-r41-r45-fixes` `cc7e0ba` |
| #317 R-5 / AFR-G-29 wording, merged as `a548f10` (2026-12-15 05:22 UTC) from `74bb14d` | `034dacd`, `74bb14d` | Codex, Duet | Codex HOLD at `034dacd`; APPROVE by both at `74bb14d` | `PR317_Codex_Review.md`; `investigations/duet/review-r41-r45-fixes` `cc7e0ba` |
| #322 port authentication design (AFR-D-07), merged as `3c2ad6c` (2026-12-15) from `02e3626`, PROPOSED docs only | `f54e831`, `3c2d487`, `46803f7`, `5f6dbe3`, `02e3626` | Codex, Duet | Duet FINDINGS at rev 1 and rev 3; Codex HOLD at rev 2 and rev 4; APPROVE by both at `02e3626`; Codex FINDINGS on PA-2 version guidance at `02e3626` after merge (design approval stands). Authorizes nothing: PA-1..PA-6 are cody's | `PR322_Codex_Review.md`, `PR322_Duet_Review.md` |
| #327 #322 verdict filing, merged as `136eb2f` | `2e73f0a` | Codex | APPROVE (nit: commit column omitted `f54e831`, fixed here) | `PR327_Codex_Review.md` |
| #329 [Codex] security principle + Rust transition readiness (R-0 proposal), merged as `ded04ab` from `b940dad`, docs only | `7068d5f`, `b940dad` | Fable, Duet | Duet FINDINGS R1-R2 at `7068d5f`, Fable APPROVE with S-1/S-2 there; APPROVE by both at `b940dad` (Duet minor M1-M2). cody: OpenSSL 3.5 LTS (22:29 UTC), build from upstream and recheck the latest 3.5 patch each build (22:38 UTC). R-0 itself is a separate decision (#331) | #329 comments; `investigations/duet/review-r41-r45-fixes` `b0e22cf`, `4816c75`, `c90c43c`, `fec25c0` |
| #331 R-0 Rust storage fault tests (test-only + error labels), merged as `6220474` from `4d8e4c9` | `f424bf6`, `4d8e4c9` | Codex, Duet | Codex FINDINGS at `f424bf6` (evidence wording), APPROVE by both at `4d8e4c9` (Duet reproduced the failpoint cases 12/12). cody confirmed R-0 approval 00:37 UTC (Duet `13bfad1`). Open README nit: 49,602 vs 49,603 are run totals; account 2 recovered 1,775 against a minimum of 1,776 | `PR331_Codex_Review.md`; `investigations/duet/review-r41-r45-fixes` `2cc7a40`, `a129fd0` |
| #336 B1 rehearsal on post-freeze C++ (CI rehearsal only), merged as `382ea6e` from `31b8718` under rule 5 | `31b8718` | Codex | APPROVE (subject to green gates; all green). No Duet verdict | `PR336_Codex_Review.md` |
| #323 test_stage_chain hold fix (Duet's scenario M flake), merged as `3baef51` from `694f6db` (main merged into `5eef922`, rule 7 range-diff) | `5eef922`, `694f6db` | Codex, Duet | APPROVE by both at `694f6db` (Codex also at `5eef922`); CI green incl. full suite run 49697002420. Deferred: Codex's optional hardening (CHECK that start() saw the hold) | `PR323_Codex_Review.md`; `investigations/duet/review-r41-r45-fixes` `ad53d70` |
| #332 S1 (TLS), merged as `9fef56f` from `7d4e4d6` (main merged into `65f6850` twice, rule 7 range-diff) | `65f6850`, `4c1bb51`, `7d4e4d6` | Codex, Duet | APPROVE by both at `65f6850`; Codex also at `4c1bb51` and `7d4e4d6`, Duet carried to `7d4e4d6` under rule 7. ci, rust, durability green. Owner one-time qualification exceptions for this PR only: RS-11 and RS-10 (both stay FAILED, tracked in #342) | `PR332_Codex_Review.md`; `investigations/duet/review-r41-r45-fixes` `f3ad040` |
| #342 Restate qualification: pin Restate and client to separate CPUs, merged as `11372ee` | `8449d64`, `a4ef60d` | Codex, Duet | Codex HOLD at `8449d64`, then APPROVE by both at `a4ef60d` subject to green gates and no new positive-mark failure. RS-08 m15 (seen_bad=20) stays FAILED and UNRESOLVED. Codex's non-blocking follow-up is #346 | `PR342_Codex_Review.md`; `investigations/duet/review-r41-r45-fixes` `e4fae14` |
| #339 [Codex] SeaweedFS and large-object storage prior art (research note, authorizes nothing), merged as `c087572` | `8a17b86`, `8eca47b` | Duet, Fable | Duet FINDINGS G1/R1/T1/D1 at `8a17b86`, then APPROVE by Duet and Fable at `8eca47b`. Fable's non-blocking notes N1-N4 (epoch authority, stuck reservations, digest agility, cost control) for any follow-up design | `PR339_Fable_Review.md`; `investigations/duet/review-r41-r45-fixes` `6a52ac6` |
| #346 Restate diagnostics follow-up: readiness timeout flag and load CPU affinity (diagnostics only), merged as `079f767` from `babc68b` | `10362a2`, `babc68b` | Codex, Duet | Codex APPROVE at `10362a2` and `babc68b`; Duet APPROVE at `babc68b` (post-merge). RS-08 m15 remains unresolved; resp_bench's `pthread_setaffinity_np` return is still unchecked (non-blocking) | `PR346_Codex_Review.md`; `investigations/duet/review-r41-r45-fixes` `014c49e` |
| #352, #354, #355 CI test-timing fixes (test only), merged 2026-12-16 as `f56cc61`, `df11ee1`, `df9fa85` | `4f007e9`, `d0a1df6`, `08a0f21` | Codex, Duet | APPROVE each at its head by both (Duet `investigations/duet/review-r41-r45-fixes` `228fd4d`: N1 #352 check weaker on slow hosts; X19 seen failing once in 8 loaded runs, UNRESOLVED; 4 tests keep their own port pickers); workflow_dispatch full suite green on each head (runs 49921969263, 49921973568, 49921976986). #352's fast job there first failed test_degrade exit 11 (64 creates after degrade >200 ms), green on its one rerun; that check's cause NOT established (128 hosted samples all <= 1 ms, #352 comment). Codex nonblocking: test_ports binds the next block directly; ports.py does not remove probe races | #352, #354, #355 comments |
| #363 [Codex] RustNet passive network observability prior art (research note, authorizes nothing), merged as `41f5c14` from `dc44dda` | `dc44dda` | Fable, Duet | APPROVE by both at `dc44dda`; Fable notes F-1..F-4 non-blocking; upstream claims spot-checked at RustNet `a850fed` by the queue thread and by Duet | `PR363_Fable_Review.md`; `investigations/duet/review-r41-r45-fixes` `db995fa` |
| #360 AFR-R-39: C++ refuses oversized metadata files unread, merged as `1668d95` from `1af8915` | `1af8915` | Codex, Duet | APPROVE by both at `1af8915` (Codex: bounded AFR-R-39 fix only; keep uncapped-file list, wrong-size superblock slot, special-file and I/O-error caveats. Duet: T17 catches 3 mutants) | `PR360_Codex_Review.md`; `investigations/duet/review-r41-r45-fixes` `db995fa` |
| #368 test_xnode X19 hold until reconnect (test only), merged as `103fb2a` from `0d7aa42` | `0d7aa42` | Codex, Duet | APPROVE by both at `0d7aa42` (Duet X19 24/24 on a merged build) | `PR368_Codex_Review.md`; `investigations/duet/review-r41-r45-fixes` `e8cd49b` |
| #369 test_xnode X26 cut once an item is held (test only), merged as `b0cf950` from `1088c27` | `1088c27` | Codex, Duet | APPROVE by both at `1088c27` (Duet X26 24/24) | `PR369_Codex_Review.md`; `investigations/duet/review-r41-r45-fixes` `e8cd49b` |
| #371 last four port pickers to tests/ports.py (test only), merged as `4841421` from `b9e041e` | `75f1566`, `b9e041e` | Codex, Duet | Codex HOLD at `75f1566` (repeated base on wrap); APPROVE by both at `b9e041e` (Duet: 2000 random trials, 0 bad) | `PR371_Codex_Review.md`; `investigations/duet/review-r41-r45-fixes` `e8cd49b` |
| #344 port authentication S2 (mutual TLS on the admin port and its dialers, AFR-D-07), merged as `ddc8632` from `8cb94a5` with cody's approval | `e786873`, `5e4f78f`, `2b48bfa`, `4cadaa7`, `8cb94a5` | Codex, Duet | Codex HOLD at `e786873` and `5e4f78f`, APPROVE at `2b48bfa`, `4cadaa7` and `8cb94a5` (full suite run 49914033630 green); Duet APPROVE carried to `8cb94a5` under rule 7, limits L1-L3 kept. S3 not authorized | `PR344_Codex_Review.md`; `investigations/duet/review-r41-r45-fixes` `7a16bc6` |
| #353 AFR-R-38: C++ refuses noncanonical WAL stream directory names, merged as `414254b` from `6b593f6` under rule 5 | `6b593f6` | Codex | APPROVE for name parsing only (not complete corrupted-directory validation). No Duet verdict | `PR353_Codex_Review.md` |
