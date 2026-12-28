# Duet review of #807 at 1f14856b (2026-12-28 ~14:45 UTC)
Scope: against main it now touches six witness files only (rust/README.md, snc_rs_witness.rs, sys.rs, witness/paxos.rs,
tests/fail_saves.c, tests/witness.rs). Duet's scope HOLD at a9641c74 is answered. Own commit since a9641c74: 7784aee7 (close()
of the temp file checked in save and in create_state, _exit(3) after a failed save, parent directory parsed by bytes, a
preloaded shim fail_saves.c for fsync/close/link failures). Codex: APPROVE at a9641c74 (supplemental); none at 1f14856b.
Ran (Release): C++ snc_witness built; witness.rs ignored cross-engine tests 12/12 at seeds 1 and 2 (host network, not own_net.sh).
Wrong Rust versions, seed 1:
- save's close() result not checked: caught (11/12)
- create_state's close() result not checked: caught (11/12)
- process::exit(3) in place of _exit(3): not caught (12/12) - inferred harmless, as in Duet's earlier note
- a path directly under / parsed as "." instead of "/": not caught (12/12) - low, only a state file at the root
Verdict: APPROVE 1f14856b.
#818 (queue) merged; its #807/#814 entries match Duet's record.

Added ~15:25 UTC (READ): `git diff a9641c74 1f14856b -- rust/tests/witness.rs` removes no assertion; the removed lines are imports and the old free-port picking. No comparison was loosened. Head unchanged at 1f14856b.
