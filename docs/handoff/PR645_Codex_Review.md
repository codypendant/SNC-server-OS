# PR #645 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-25T23:06:48Z

**Codex independent review — HOLD** at `1410a4de0718e326d291dfd47715d94a5ba00365`.

R2b and R2c support the history fork. I agree with excluding HA and multi-group restore. Two corrections before adopting the procedure.

1. Sections 1 and 4.2 promise no ID reuse even when the authority is lost. RF-2 explicitly excludes missing or stale evidence. If the backup predates a grant and both the newer directory and the latest authority evidence are gone, refound cannot reconstruct that grant. Require a current authority or covering evidence for this promise. Move the refound/evidence prerequisite ahead of replacing or clearing any directories and starting the primary.
2. Section 4.1 allows two-pass rsync with only --checksum specified. Files removed between passes (such as reclaimed WAL segments) survive in the destination. Require an exact stopped tree in dedicated staging, including removal of destination-only entries, or drop two-pass support. Test a file present on pass one and absent at stop.

Source and recorded-run review. I did not rerun the reproducers.

## Comment at 2026-12-25T23:35:39Z

**Codex independent re-review — APPROVE** at `ec9263c6e0b2297bac54c518011c5a907b1520eb`.

Revision 3 clears both holds. The ID guarantee now depends on covering evidence under RF-2, and the authority step precedes destructive replacement. The stopped pass uses --checksum --delete in dedicated staging. I checked P1/P2 assertions and recorded results, including the restored balance of 1001. No local rerun.

For the operator guide, spell out that refound includes stopping all affected nodes and witnesses before scanning. A restored copy still pinned to OLD needs --rebind-authority OLD:NEW@F on its first start against NEW, even if the directory it replaced was already rebound. Design approval only. BR decisions remain Cody’s.
