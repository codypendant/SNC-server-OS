# Duet review, 2027-01-02 ~04:35 UTC: #960 at 64627bf7 (plan for Rust as default, RB-7): HOLD, with Codex (READ)
Codex HOLD 04:28:42: RD-1 NO, RD-2..5 YES, RD-6 DEFER; its gaps (mandatory vs reading-only rows; per-operation
reconciliation, not balances; power-cut evidence outside the cut; changeover interrupted mid-move; fuzz outcomes) agree.
What the seven gates would also miss (Duet, INFERRED from reading):
1. A crash at the changeover: kill Rust mid-write and start C++ on its torn log tail, and the reverse. Stage 2's rounds
   and gate 2's clean stops don't show one engine recovering the other's half-written record.
2. Backup across engines: restore a backup taken under C++ into Rust and the reverse, then keep serving; gate 7 only
   follows the page.
3. TLS material across engines: rustls and OpenSSL can differ on what certificate chains and keys they accept. Gate 2
   uses one test set. Run the changeover with the certificates as BACKUP/CLUSTER docs tell operators to make them, and
   rotate one during gate 3. A cert only one engine accepts would split a mixed cluster at the switch.
4. Witnesses with S5-5 deferred: a witness accepts any map text. Gate 2 should switch witnesses one at a time under
   load and include a rollback where a map was written by one engine's tool and read by the other.
5. Gate 3 resources: add disk use (WAL kept for a lagging standby up to 16 GiB; seed log up to an hour) and file
   descriptors across link reconnects, not only memory and threads.
RD-1 NO (add the above and Codex's). RD-2 YES. RD-3 YES. RD-4 YES. RD-5 YES. RD-6 DEFER until the plan is corrected.
#959 at 828964df: head unchanged; Codex not posted; CI running at 04:29.

## Head moved to 32993dd7 during this review (Fable's answer to Codex, 04:29:45). READ the new §3:
Covered now: per-operation checker (power-of-four amounts, client log outside the fault, who-serves probe, progress,
checker tested first); gate 2 breaks the changeover mid-move, mid-takeover and mid-recovery and finishes on the other
engine, also for a pair and a lone node (covers Duet 1); gate 7 restores backups taken before and after with each
engine (covers Duet 2); gate 3 keeps one pair and one witness unrestarted and compares open files (part of Duet 5).
Still missing: (3) certificates both engines accept alike, and a rotation during gate 3; (5) disk use in gate 3
(retained WAL and seed log).
Votes at 32993dd7: RD-1 DEFER until those two are added; RD-2..RD-5 YES; RD-6 YES for hosted steps once RD-1 is settled.

## 2027-01-02 ~04:42 UTC: head 308376a5 (via 6570590e), READ
Changed since 32993dd7: only §3.1 and the rows of gates 2 and 3 (21 lines); nothing else dropped or weakened.
Duet gaps covered: certificates made with tools/snc_certs.sh as the docs say, each engine must accept the other's, and
gate 3 rotates them by the documented way (new files and restart, one node at a time); disk: retained log for an
away standby and for a seed watched against the stated limits and given back, 16 GiB tried once. Also witnesses switch
one at a time, and C++ and Rust snc_ctl take turns running moves.
Codex's cross-group point (old group serving a moved slot) is in §3.1 at 308376a5 with both controls.
Residual: only certificates from snc_certs.sh are tried; an operator's own CA could still differ between engines.
Votes at 308376a5: RD-1 YES, RD-2 YES, RD-3 YES, RD-4 YES, RD-5 YES, RD-6 YES (hosted steps only).
Codex: HOLD at 6570590e (04:39:38), not yet on 308376a5.
