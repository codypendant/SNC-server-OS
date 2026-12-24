# Duet reviews, 2026-12-24 evening: PRs 649, 651, 654, 655, 647, 645, 644

Heads rechecked just before writing. Codex: no verdict on any of these heads (Codex is at a limit, per the project chat).

## PR 649 at `7a3de208` (Rust cross_engine: no InUse from a sibling test's child; test only) — APPROVE
- Ran: the ignored cross-engine tests (`--ignored --test-threads=8`) in two parallel loops of 25, C++ `xengine` built from the same base. main: **17 of 50 runs failed**. This PR: **0 of 50**.
- Mutants: xengine child not under the mutex: 7 of 40 failed (caught). Reopen not under the mutex: 0 of 40 (survives under the normal suite, as the PR says; its forced check was a scratch test we did not rerun).
- Read: every `Shard::open` and child spawn in the file is wrapped; `init` and `recover` are not, and need not be (init's lock file is new per test; `recover` takes no lock).

## PR 651 at `145816a7` (test_degrade: wait for every shard to degrade; test only) — APPROVE
- Ran: `test_replication` once, passes. The original failure was not reproduced here (the PR says it is rare: about 1 in 1,400).
- Read: the wait exits 13 if any shard never degrades, so a real degrade bug still fails the test. The assertion it guards (no wait after degrade) is unchanged.

## PR 654 at `4f3a4f6e` (Rust: a crash during init leaves init to run again) — APPROVE
- Ran: `cargo test --release --features faults`, all pass, including `init_crash`.
- Mutants on `init_crash`, each caught: empty-`s000` check dropped; valid-copy check dropped; top-level names unchecked.
- Read: re-init only when there is no valid superblock copy and the directory holds exactly what init makes before its first copy, with `s000` empty. A used space always has a segment, so it is never re-initialized. A C++ directory caught mid-init (other files present) refuses in Rust: the safe side.

## PR 655 at `3e379da6` (dlw.py: retry the replay-log download; test only) — APPROVE
- Ran: curl 8.5 with the same flags against a local server that answers 503 twice, then 200: two 503s printed, exit 0, correct body.
- Note (not this PR): the sources come from a short commit in a URL with no content hash check.

## PR 647 at `8ac75ede` (AFR-R-53, format 3) — APPROVE (our F-1 answered)
- Read: the only change since `4a42d61b` is `docs/handoff/PR647_Owner_Decision.md`; code unchanged, so our runs at `4a42d61b` stand (11 of 11 cases refuse, controls recover, digest mutant caught, format-2 directory refused).
- Checked in the project chat: the coordinator's 19:49:43 post stated the full cost (every existing C++ and Rust directory refuses to start) and the manifest-only alternative; cody answered at 21:06:00 "Keep it for now." The record quotes both accurately.

## PR 645 at `1410a4de` (backup and restore design rev 2) — APPROVE (our F-1 answered)
- Ran: `ha_restore.py` once on a build of this head: H1 and H2 match the recorded output. H1 restores and fails over correctly; H2 (a failover since the copy) fails closed.
- Read: BR-3 now covers a standalone node and a static pair only; witness HA is out of contract for now, with H2 as the reason. N-2 answered: `lease_authority` holds only the authority's ID (T6). Our XFS copy runs are cited correctly.

## PR 644 at `ad9bf83f` (lease records) — APPROVE (our N-1 applied)
- Read: the timing now reads "within 0.9 s" in GUARANTEES and STATUS.
