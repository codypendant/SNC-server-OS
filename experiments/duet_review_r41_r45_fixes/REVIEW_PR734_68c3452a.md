# Duet review: PR 734 at `68c3452a` (revision 3, docs only)

- Head rechecked. Codex: HOLD at `c8b37f29` (13:08 UTC) on the witness's unbounded term increment; revision 3 answers
  it; Codex has not yet re-reviewed `68c3452a`.
- Verdict: **APPROVE revision 3 as a proposal.** ST-1 yes, ST-2 yes, ST-3 yes (case B run above term 0 first),
  ST-4 not yet. Runs from REVIEW_PR734_c8b37f29.md stand; nothing new run.

## Read
- `tools/snc_witness.cpp:1194` at `b550718`: `want.term = base.term + 1` with no bound, inside the proposal that
  decides before any node acts. Codex's point holds; rev 3 bounds it there first.
- Rev 3's upgrade note (an older witness can still record the unexecutable promotion; the engine then refuses, so the
  group stops serving but no term wraps) follows from the code above. Inferred, not run.
- Section 7 now branches first (serving primary vs held primary) and keeps both directories; my earlier note about other
  readers of a standby's term is in 6.3 as a slice task.
