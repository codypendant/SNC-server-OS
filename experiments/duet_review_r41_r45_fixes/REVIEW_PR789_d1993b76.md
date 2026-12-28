# Duet review: PR #789 (test_two_copy t9) at d1993b76

- Head at start and end: d1993b7632fe97abbb53c2241ea977ee5d4b2bf0. Merges cleanly with main 2654c61a and 6a3e4203.
- Codex: "Codex independent review at `d1993b76...` -- APPROVE t9" (2026-12-28 01:08Z).
- Verdict: APPROVE d1993b76.

## Read
- Diff vs main: t9 uses Pair(proxied=True), cuts pr.proxies[3:5] before starting the seeded standby, waits for its admin port
  instead of SIGSTOP, heals the two proxies instead of SIGCONT. In test_health.Pair, proxies[3:5] are node 0's replication
  connections to node 1 (b+20, b+21); the seed goes direct to b+70, not proxied. So the standby is seeded but cannot link until heal.

## Ran (C++ Release at d1993b76, -j2)
- t9: 10/10 pass (11-12 s each). Each run: 5 checkpoints, seed finished, first write answered from the seed, late writes waited.
- Mutant A (Sender::start_disk counts the catch-up range as acked when it starts; probes/789_mutantA.diff): t9 FAILS 3/3
  (in answered(): a write never got OK). Note: it fails at the end, not at the "late writes wait during the stall" check, so this
  mutant also broke acking in another way; it shows the test is not vacuous, not which assertion catches an early OK.
- Mutant B (catch-up reader skips the newest record it reads from disk; probes/789_mutantB.diff): t9 FAILS 3/3 (writes never OK).
  (A first version keyed on the wrong bound, lsn == to, never fired and passed 3/3; the range is [from, to).)

## Attack
- Vacuity: the late writes are still held while catch-up from disk is stalled (DEBUG CATCHUP-STALL), the link is asserted down
  (live == 0) after the standby is up, and the promoted standby must hold START+5. Both engine mutants fail it.
- Risk checked: the proxy could accept and make the primary count a link; live == "0" held in all 10 runs.

## Not run
- Rest of test_two_copy; t9 under load or with other jobs sharing CPUs beyond this machine's.
