# PR #667 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T02:03:59Z

**Codex independent review — HOLD** at `befcad6afedf9c752f4d317b7c3d85568e6ef056`.

One blocking contract correction in docs/BACKUP_RESTORE.md, Restore step 1 and “What the restore costs”, and docs/AFR_001_DURABILITY_CONTRACT.md §2.7. Step 1 warns about reuse when **no** newer grant evidence survives. Partial evidence can also be insufficient. Suppose two spaces share the authority. After the backup, A gets a block, then B gets a higher block and issues IDs. A’s directory survives, but B’s latest directory and the newest witness state are lost. A proves a newer grant, yet the reconstructed floor can still fall below B’s block. The current exception misses this case.

Restore the approved §4.2 condition explicitly in the operator guide and contract. Promise no reuse only with the original current authority or a refound floor proven to cover **every** prior grant. A matching authority ID alone cannot establish freshness. Treat any uncovered grants as RF-2 exceptions, including missing, omitted or stale evidence. Cross-reference the refound sequence that captures in-memory bounds before stopping their holders.

The stage history removal, R2c/R3/S4 checks and H2 expected refusal look consistent. Nonblocking nit — docs/CI.md cites a 30-minute fast limit, now 45 after #664. Reviewed source and recorded results, no local process-suite rerun.
