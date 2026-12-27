# Duet review: two-copy build. PR 717 `d1fdbce5`, PR 719 `222cb538`, PR 721 `f1b1bb56`, PR 722 `a63dd536`

- Heads rechecked. Codex: 717 APPROVE at 1733eda1; 719 HOLD at 9e75da27 (STATUS ha after link loss); 721 HOLD at
  7e0cc2d0 (recovered session replay); 722 HOLD at 209095ac. No Codex verdict on the new heads at writing.
- Owner build go checked in the SNC OS chat: 06:05:52 UTC, "Yeah, I'm going to go yes with your recommendation."
  Matches `docs/handoff/TC_Build_Go.md`.
- Verdicts: **717 APPROVE**, **719 APPROVE**, **721 HOLD** (with Codex, reproduced), **722 HOLD** (follows 721).
- Stack note: 721 (`f1b1bb56`) and 722 (`a63dd536`) merged s2 before its fix `222cb538`; neither contains it yet.

## Ran (build of 721 at `7e0cc2d0`; 717 and 721's new heads differ from it only by a merge of main)
- `test_two_copy.py` all 16 cases: pass (t4, t6a, t6b, t7a, t7b, t9, t10 included).
- ctest: test_restart_yield (y17), test_baseline_ha, test_primary_lease, test_async_failover, test_ckpt_failover,
  test_backup_restore, test_lease_growth, test_promote_guard, test_lab_witness_guard, test_profile_check: 10/10 pass.
- Mutant: `allow_degrade(true)` put back after NOT READY: t1 fails (writes answered OK on one copy). Caught.
- Mutant: TC-4 refusal removed: t5 fails (the lone `--witness` node starts). Caught.
- **Codex's 721 finding, reproduced 2/2** (`probes/two_copy_721/resume_replay.py`): session seq 1 OK on two copies;
  standby killed; seq 2 sent and waiting with NOT READY recorded; primary killed and restarted with
  `--resume-single-copy 0`, standby still down; the resend of seq 2 on the original session is answered OK (replayed)
  at once, while STATUS on the same node says `achievable=wait live=0`. A durable OK on one copy, against TC-2.
- 719 at `222cb538`: `test_two_copy.py` (its S2 version, s1 to s7) passes, incl. the new s7 (first STATUS after link
  loss says wait). Mutant: summary using the cached pairing without the live check: s7 fails. Caught.

## Read
- 721: `snc_server` no longer calls `allow_degrade` anywhere. `paired()` dereferences `sender_` only when
  `repl_paired_` is set, which happens only where a sender exists, and no code resets `sender_`.
- 722: agree with Codex that "an OK needs both copies" should say durable writes; an APPLIED request is outside TC-2.
  It also must wait for 721's fix before marking AFR-R-58 fixed.
