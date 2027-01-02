# Duet review, 2027-01-02 ~02:56 UTC: #956 at d8e210f8 (Rust Stage 5 result): APPROVE with one wording point (READ)
Two small test changes plus the result document; no engine code.
POINT: §6 S5-8 says the 69 partial rows are "numbers, words and counters". Four of them are safety guarantees:
guarantee.AFR-G-38 (both shards have the new map before either resends unsettled follow-ups: the D-29 area),
guarantee.AFR-G-64 (every connection checks the member's identity; shown for links only), contract.shard.withdraw.
links-closed (a fenced node stops running follow-ups itself), contract.engine.wait-lsn.withdrawn (a seal waiting on a
silent standby). Say so in §6, keep them open in SNC_GUARANTEES.md, and test them before any RB-7 switch.
S5-8 YES on that condition. S5-9 YES: a plan only, no switch and no R640 run without a further yes.
§2.1's mapping of C++ in-process cases to Rust tests is by reading, as it says.
