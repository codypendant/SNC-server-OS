# Duet review: PR 721 at `c4eb1842` (recovered resend on a new shard)

- Head rechecked. Codex: HOLD at `c4eb1842` (11:55 UTC), blocking on the unseeded-standby proof.
- Verdict: **HOLD**, with Codex.

## Ran (build of the head)
- `growth_replay.py` (2 to 4 shards, 16 sessions): 0 one-copy OKs in 2/2 runs (was 7 of 16 at `de4b303c`). Fixed.
- `test_two_copy.py` full: pass, incl. new t7d and the strengthened t7c and t7c_ckpt.
- Mutant: the new zero-position gate removed: t7d fails (resends answered OK before the standby is proven). Caught.

## Fable's reported limit (not reproduced by Duet)
- Fable reports: after a changed `--shards`, a cleared standby started without `--seed-from` is accepted as in sync;
  after a failover to it, 6 of 20 acknowledged balances were right. Duet's attempt (`unseeded_growth.py`) did not reach
  a valid run: in this harness the restarted primary never became ready with the new standby, so nothing was
  promoted and the result says nothing either way. NOT RUN, in effect.
- Read, agreeing with Codex: the new gate in `replay_if_seen` releases a recovered replay once every shard has counted a
  `sync_ready()` proof, so it trusts the same proof that Fable's case shows can be wrong. An acknowledged-write loss
  after a supported operation (growth, then a standby replacement) should block this PR, with at least a fail-closed
  guard (refuse an unseeded replacement standby after a shard-count change, or require `--seed-from`).
