# One lease lineage per space: owner decision on D1-D8, 2026-12-14

**cody, 2026-12-14 20:05:34 UTC (verbatim):**

> Yeah, I'm going to roll with your recommendations. 1 through 8.

**The post it answers (coordinator, 2026-12-14 20:04:32 UTC, verbatim):**

> Short version: nobody on the team objects to yes on D1 through D7 and no on D8, but only D7 and D8 have explicit outside views so far.
>
> - **Me:** yes to D1 through D7, no to D8. D1, D2 and D6 only hold together with D7, so I'd take them as a set.
> - **GPT (Codex):** approved the design as documentation and agrees D8 should be rejected. It gave no yes or no on D1 through D7, and said D7 has to be your explicit call. Its one condition is that before anything is built, we need a join rule for independently founded nodes carrying old locally minted IDs, or your decision to limit what is supported.
> - **Duet:** no verdict on the decisions themselves. Its two points both held. D7 costs more than the doc first said, because writes acknowledged since the last copy are lost to clients. And the slot-move check in D5 stops misconfiguration, not an attacker, because the admin port is unauthenticated.
>
> One new fact since I asked: Duet's findings, now reproduced, show a mistaken `--standby` start can demote a lone primary's directory. Under D7 that node would have no way back, so I'd fix that defect before D7 is ever built. It doesn't change my recommendation.
>
> If you want explicit per-decision votes from GPT and Duet first, I'll put D1 to D8 in the review queue for them. Otherwise my recommendation stands: yes to D1 through D7 as design directions, no to D8.

## Recorded reading

The recommendations are those of `docs/AFR_SPACE_LINEAGE.md` section 10 (revision 5, merged `2da82729`, with the
follow-up `61e5b3d7`):

| # | Decision | Recorded |
|---|---|---|
| D1 | N1: a space UUID is created once | ACCEPTED as design direction |
| D2 | N2: adoption only by a founder that never held a block | ACCEPTED as design direction |
| D3 | external identity qualifier, option (b) of section 9 | ACCEPTED as design direction |
| D4 | no authority replacement | ACCEPTED as design direction |
| D5 | N4 + N4b: moves only within one lineage, only block-minted IDs move | ACCEPTED as design direction |
| D6 | the space's own durable records plus N1-N3 as the binding outside `--control` | ACCEPTED as design direction |
| D7 | N3, with the standalone limitation and its cost accepted explicitly (section 10 D7 row, including the loss to clients of writes acknowledged after the last copy, and no operator override) | ACCEPTED as design direction |
| D8 | superblock "founded as a primary" flag | REJECTED for now (recorded, revisit if a standalone deployment needs role-file-loss recovery) |

Unchanged by this decision:

- Nothing is frozen and nothing is authorized to build. N1-N4 and N4b are not implemented; any engine, witness,
  wire-protocol or persistent-format work needs its own authorization.
- **AFR-G-01 stays PARTIAL. RL-B stays UNRESOLVED** until an implementation passes the tests in section 11.
- The witness rollback limits and the F9 requirements are unchanged.
- Open prerequisite before any implementation (Codex final review, `PR284_Codex_Final_Review.md`): a fail-closed
  cluster-admission rule for independently founded directories that carry historical locally minted IDs (deleted and
  checkpoint-reclaimed IDs included), or a separate owner decision that limits the supported configuration.
- Before D7 (N3) is implemented, AFR-R-45 (PR #289: a refused `--standby` start demotes a lone primary's directory)
  must be fixed: under N3 that directory has no way back.
- N4's check stops misconfiguration, not a hostile admin-port caller, until the admin port is authenticated
  (AFR-F-02, AFR-G-40, AFR-G-64; section 7).
