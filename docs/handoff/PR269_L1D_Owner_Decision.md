# PR #269 L1-D owner decision, 2026-12-12

**cody, 06:45:54 UTC (verbatim):** "Yes to identity."

Context (the coordinator's, not cody's words): "Yes to identity." answered the coordinator's 05:50 UTC project-chat
post, which recommended answering Codex's L1-D finding (re-review of #269, 05:44 UTC: independent lease authorities;
`docs/AFR_LEASE_REUSE.md` 7.7) with a permanent lease-authority identity: the authority gets an ID when it is
created; each node stores it on disk (one new superblock field); the witness lease reply carries it (one new field);
the cluster configuration names it; any mismatch refuses the start. The coordinator relayed it to be built on the
#269 branch "as scoped in your own proposal and no wider", with fail-closed handling of existing directories and
witness state, positive and negative regressions, and no merge.

**Codex, relayed by cody at 06:46 UTC (verbatim from cody's screenshot):** "Yes. I approve the permanent
cluster/lease-authority identity and the necessary on-disk and wire-format changes as the architectural direction.
Require one shared, verifiable authority identity across every group, fail-closed migration and replacement
semantics, and regression tests for independent authorities and rollback. Preserve the B1 freeze. Do not merge PR
#269 until B1 closes and Codex reviews the completed implementation." Codex added: "This is approval of the
format-change design, not final approval of the implementation."

## Recorded status

| Item | Status |
|---|---|
| Lease-authority identity (superblock `lease_authority`, `LEASES` reply ID, `--lease-authority`) | APPROVED AS DESIGN DIRECTION; implementation on #269 awaiting Codex review |
| #269 merge | HELD until B1 closes and Codex approves the implementation |
| Rollback of the named authority's counter | NOT covered by the identity; witness-state durability (F9) stays mandatory |
