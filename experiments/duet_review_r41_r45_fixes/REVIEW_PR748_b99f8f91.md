# Duet review: PR #748 (AFR-R-60 T2) at b99f8f91ccf9d2399384a25bbc20bc5799b91dc2

- Stacked on #739 (base claude/afr-r60-t1 = ce9d41ce). Heads reviewed: dadde51b (head when this review started) and
  b99f8f91 (pushed 16:52 UTC: "every shard leaves the older primary before any answers the new one"). Head rechecked
  via gh api at the end: still b99f8f91.
- Codex: HOLD at dadde51b (old-link cutover). **No Codex verdict yet at b99f8f91.**
- **Verdict: APPROVE b99f8f91** (Duet only; Codex's re-review at b99f8f91 is still owed). dadde51b: FINDINGS
  (Codex's cutover gap, reproduced below), superseded.

## Ran
All on RelWithDebInfo builds in /tmp/duet739/b748, OpenSSL /home/user/openssl-3.5.10.

### At dadde51b
| What | Result |
|---|---|
| test_standby_term x6, test_lease_wire, test_lifecycle, test_afr_r42, test_afr_r33, test_lease_authority, test_replication, test_cluster, test_xnode | all pass (lifecycle/r33/lease_authority/replication first aborted when the disk filled; each passed rerun alone) |
| test_standby_term_pair.py (plain, quick, usual, cleared, checkpoint, restart, held, no_witness); also with SNC_TEST_TLS=1 + tests/tls_suite | pass / pass |
| test_promote_guard, test_two_copy, test_restart_yield, test_proven, test_sync_readiness, test_ckpt_failover | all pass |
| experiments/afr_standby_term/standby_term.py (from PR 734 head) plain usual cleared no_witness seeded rejoin quick | promoted x6; no_witness "one primary" (main: never promoted / both acknowledge) |
| Mutants: M4 answer before commit; M5 proof kept (stale shard term); M6 snc_server STATUS stale term; M7 old link kept | caught: test_standby_term:191; :214; test_standby_term_pair plain ("node 0 proven at term 1" timeout); test_standby_term:216 (M4 also test_lease_wire:287) |
| Probe duet_probe_cutover (pause shard 1's poll right after its term load) | CONTROL: old link gets 0 acks, EOF. HOLD: shard 0 answered the term-3 Hello, then the term-0 link still got 1 ack echoing ping 777, then EOF. Reproduces Codex's HOLD (ack -> old primary's auth_until_ extended after a newer primary was answered). Proof not counted (STATUS proven 0). |

### At b99f8f91
| What | Result |
|---|---|
| test_standby_term x6 (incl. new one_cutover), test_lease_wire, test_afr_r42, test_lifecycle, test_afr_r33, test_replication, test_lease_authority, test_xnode, test_cluster | all pass |
| test_standby_term_pair (plaintext and TLS env), test_promote_guard, test_proven, test_two_copy, test_restart_yield, test_sync_readiness, test_ckpt_failover | all pass |
| standby_term.py plain usual cleared no_witness seeded rejoin quick | same as above: promoted x6, no_witness "one primary" |
| Probe duet_probe_cutover2 (pause shard 1 inside poll with a live term-0 link, term-3 Hello on shard 0, ping on old link, release), 3 runs | 3/3: new Hello silent while shard 1 held (disk already term 3); after release the old link's ack (+0.7..0.9 ms) and EOF (+0.7..1.2 ms) both precede the term-3 answer (+1.0..2.0 ms). Ordered. |
| Mutants: M8 no barrier; M9 publish before barrier (hold moved too); M9b publish before barrier, hold kept after; M10 admit compares to shard term instead of node term | caught: test_standby_term:204; :204 (3/3); :205 (2/2); :205 and test_lease_wire:315 |
Sources restored after each; worktree clean at b99f8f91; probes in out/probes/.

TLS note: the TLS runs used SNC_TEST_TLS=1 and tests/tls_suite on PYTHONPATH as tls_suite.sh does; I did not
independently confirm TLS was engaged (the test prints nothing TLS-specific).

## Read (b99f8f91)
- admit: newer term only after space/term/validity/fencing/authority/history checks; compares with the node's
  published term; returns kAdopting (Hello left pending, re-judged each poll, closed at the Hello deadline).
- adopt_term (adopter thread, Op held): control_mu_ -> seed_->mu, write superblock, release seed lock, run_on_all_
  Receiver::adopt (drop link, shard term = T), then publish NodeTerm::now. Lock order matches checkpoint; seed lock not
  held across the shard wait. stop() sets wanted=~0 and joins.
- STATUS/HEALTH/PROMOTE read eng.term(); proof counts only if proven_ == now + 1; replication_status zeroes proven if
  the term moved while asking. PROMOTE parser now refuses t > kMaxTerm (Codex's #739 note).

## Attack, and what remains (inferred unless marked)
1. Old-link cutover (Codex): fixed at b99 - run (probe 2, M8/M9b).
2. Window between disk write and publish: shards have dropped old links, but STATUS still says the old term with the
   old proof (drop() keeps proven_). A witness or no-witness PROMOTE acting then gets t = old+1, which promote() refuses
   under control_mu_ once sb_.term = T. Harmless to safety; at worst one refused promotion. Not run.
3. Diverged tail: a returned primary with unshipped records adopts T before the primary finds the divergence after the
   answer (design table accepts it: copy stays unproven). Not run. Combined with the REPLICATION.md limit now
   documented (no plain primary start of a standby directory without witnesses while the partner may serve).
4. A high bogus term from a primary that passes every identity check is adopted (documented "not solved").
5. Restart not supported on one Engine (snc.h), so wanted=~0 after stop() cannot strand a later start.

## Not run
Full fast/slow suite (only the suites listed), ThreadSanitizer, older-witness mixed versions, test_pilot, a
process-level diverged-tail returned primary, the M6 stale-STATUS mutant at b99 (ran at dadde51b; the code it targets
is unchanged).
