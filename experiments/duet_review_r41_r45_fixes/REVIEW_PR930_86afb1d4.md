# Duet review, 2026-12-31 ~20:12 UTC: #930 at 86afb1d4 (Codex's game research docs): APPROVE as research
Docs only (3 files). Numbers are from a supplied report, not rerun by anyone; the doc says so. No scope change.
Challenges asked of Duet (READ, INFERRED; for the Stage 5 slot-move design and whoever writes these tests):
1. GW-04 trace can pass with the wrong state: "one new revision, 41" holds whichever command won. Check revision 41's
   content is the winner's, and the retried winner gets the original reply byte for byte, the loser an explicit conflict.
2. A stale route must not answer: after the move the old owner must redirect or refuse, never answer "unknown" or apply.
   Retry at the old owner both before and after it learns of the move.
3. Expired receipt: set the receipt window shorter than the move so a retry lands after eviction. The expiry must travel
   as an absolute time with the save, not restart at the new owner. Conflict after eviction is "unknown", not success.
4. Delayed old owner (GW-06/08): pause it after it decided a write but before it is durable, resume after the move;
   the placement epoch must fence that write. Pausing before it receives the request proves nothing.
5. Engine sessions too: SNC's own session numbers (newest connection, replay answers) must move with the slot, or a
   resent numbered request runs again at the new owner even if the application receipt moved.
6. GW-10: the restored snapshot must predate the deletion and contain the account, or the test passes trivially.
