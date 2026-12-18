# AFR-R-49 fix design: owner decision

- Decided: 2026-12-18 02:54:39 UTC, by cody (codypendant), tapping a decision card in the project thread
  "Harden ObjectID lineage and WAL recovery".
- Card question, verbatim: "Approve the AFR-R-49 fix design package (PR 422) for building on a branch?"
- Option tapped, verbatim: "Approve the design". Its stated consequence was: "Records your yes to the
  package: flock barrier slice, io_fence file, Rule Q, Rule I, rollback ban. The slice gets built on a
  branch; nothing merges before R640 T3 and both reviewers."
- The other option was "Hold".
- Design: docs/AFR_R49_FIX_DESIGN.md, PR #422 at head 0475dd737dcd8b641fce5b504111a69e2ec12235 (rev 5c).
  - Codex: APPROVE design at that head (comment 7828205515).
  - Duet: approved f642041 on condition of two wording lines. 0475dd73 applies exactly those and nothing
    else, so the coordinator carried the approval to 0475dd73 (comment 7828453729). There is no Duet
    exact-head verdict at 0475dd73; if Duet objects at that head, the approval is reopened.
- Evidence: PR #421 (merged c971b74b), experiments/wal_gap_late_write/.

## What was approved
1. Build the flock barrier slice:
   - writers flock every file a ring writes (WAL segment, spare, checkpoint part);
   - every start locks every file under wal/s*/ and ckpt/*/ before reading, with a 120 s bound, and
     refuses past it.
2. The io_fence file: a new auxiliary file in the data directory. No existing format changes.
3. Rule Q: a directory last written by a pre-fix binary is adopted (`--io-fence-adopt`) only after the
   machine's kernel has rebooted since that binary last ran.
4. Rule I: if a pre-fix directory was restarted after a crash or kill, or its history is unknown, every
   standby that caught up from it across such a restart (or at all, when the history is unknown) gets a
   whole-node reseed (OD-13) before it is trusted. The primary's own
   recovery check either refuses with the gap or passes.
5. Rollback prohibited: no old binary on a directory that has io_fence. This joins R-23.

## Limits
- Authorizes building the slice on a branch, with the usual PR and review.
- The implementation does not merge to main until:
  - T3 has run on the R640's /srv/snc-data (ext4, kernel 6.8.0-149 per R640_TOPOLOGY manifest b);
  - Codex and Duet have both approved its exact head.
- Nothing else is accepted or frozen by this decision.
