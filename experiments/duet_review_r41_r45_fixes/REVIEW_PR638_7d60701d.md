# Duet review: PR 638 at `7d60701d` (durability contract: snapshot restore and clone-as-peer out of contract; FS-3)

- Head `7d60701dbbc7394a5bcf857617a3fd556c0aa0b2`, rechecked. Codex: APPROVE at this head (04:18 UTC). We differ: see F-1.
- Verdict: **FINDINGS** at `7d60701d` (read only; one-line docs change).

## F-1. The contract still offers a "restore from outside SNC" as a repair
Section 3 of the same contract (sole-copy damage, around line 345): "The operator chooses between a restore from outside SNC and an unsafe override (G-35, case 5c); SNC never chooses." The new 2.7 row makes restoring a snapshot of a data directory in place out of contract, "whatever file system took it". Read together, the contract names as an operator repair a step it now declares out of contract, with no cross-reference. Fix: either say in the new row that the sole-copy repair is the one place an outside restore is the operator's choice, with the guarantees the contract then drops, or reword section 3.

## F-2. A plain file copy is not covered
The row names file-system, volume and VM snapshots. A directory copied with `cp` or `rsync` while the node is stopped, then restored in place or started as a peer, has the same effect (whole-store rollback, identity copy; FM-8, FM-15) and is not named. Suggest "any copy of an SNC data directory, including a file-system, volume or VM snapshot".
