# Duet review: PR 734 at `c8b37f29` (AFR-R-60, returned standby of an older term; evidence and PROPOSED design, rev 2)

- Head rechecked. Codex: HOLD at `458d91e5` (13:00 UTC); Fable's revision 2 at `c8b37f29` answers it; Codex has not yet
  re-reviewed revision 2.
- Verdict: **APPROVE revision 2 as a proposal.** ST-1 yes, ST-2 yes (A1 with rev 2's promotion-order and highest-term
  rules), ST-3 yes (only after step 5 is run above term 0, as rev 2 says), ST-4 not yet.

## Ran (the PR's script, on a build of #721 `1db7c92b`, which contains main `b550718`; not on main itself)
- `plain`, `usual`, `cleared`: READY recorded, primary `achievable=ha`, standby at the older term with `proven=0`;
  never promoted after the primary was killed; the old primary started again served every balance. 2/2 each.
- Controls `seeded`, `rejoin`: promoted in about 1 s with every balance right, 2/2 each.
- `no_witness`: both nodes primary at term 1 and both acknowledge a deposit, 3/3. `no_witness_seeded`: one primary,
  2/2.
- Not run: `quick`, `workaround`, the diag build, any build of A1.

## Read at `b550718` (confirms rev 2's source claims)
- `replication.cpp:854` refuses only `h.term < cfg_.term`.
- `snc_server.cpp:2368` calls `eng.promote()` with no term; `engine.cpp:1723` computes `sb_.term + 1` itself, so an
  adoption between guard and promote would change the executed term. Rev 2 passes `t` in.
- `shard.cpp:3007` proven is `proven_ == term + 1` with `proven_` starting at 0, so at term 2^64-1 an empty proof
  counts. Rev 2 makes that term invalid.

## Attack (inferred)
- A1 lets any primary that passes every identity check raise the standby's stored term before the standby has caught
  up, so a directory's term stops meaning "copy is complete to this term". Rev 2 names this for restore step 4; the
  slice should also check every other place that reads a standby directory's term as evidence (restart yield, `--rejoin`).
