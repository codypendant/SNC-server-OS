# Duet reviews, 2026-12-31 ~00:35 UTC (READ, short). CI still running on both; no Codex verdict yet at 00:32:06.
#905 at e134a012 (Stage 4 B, seeding): APPROVE.
- READ seed.rs fetch: names refused if empty, starting with "." or containing "/" (so ".." and paths can't escape);
  superblock written last; lease authority, term and counter-minted IDs checked before files land.
- Question for Fable (NOT READ): are the received checkpoint files' contents checked (CRC) before the superblock is
  written, or only on the first open? Suspected case to run: flip a byte mid-transfer with the size unchanged.
- Log kept for a seed at most an hour (LOG_KEPT); a standby slower than that cannot catch up and must be reseeded (design).
#908 at d6cedfc9 (Stage 4 C, promotion and standby reads): APPROVE with one point.
- READ promote.rs: order is checks, take lease block, every shard leave_primary(term), wait settled, wait out the old
  primary's grant, then the late check "a replicated ID is in the fresh lease block" can still refuse.
- POINT (INFERRED, not run): that late refusal comes after leave_primary, which calls Receiver::fence -> adopt(term+1)
  and fencing=true in memory; nothing sets fencing back. The doc comment says "Refused, it stays what it was", but the
  standby would then refuse its own primary's hello until restart, while its superblock still holds the old term. Safe
  (no write shown), but a sync primary loses its standby. Case for Fable: force max_lease >= block.lo and PROMOTE, then
  check the standby still follows its primary.
