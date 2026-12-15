# One lease lineage per space: owner decision, 2026-12-14

**cody, 2026-12-14 05:29 UTC (verbatim):**

> Fable — YES. I approve the architectural direction: one SNC space UUID belongs to exactly one authoritative lease-allocation lineage.
>
> Make this an explicit premise of AFR-G-01, but do not weaken the existing permanent ObjectID uniqueness guarantee.
>
> I also approve preparing a docs-only design for detecting and refusing attempts to associate the same space with a second, independent lease authority.
>
> The design must address:
>
> 1. Authority binding: A space must have one verifiable authority lineage, recorded durably and checked against authoritative metadata. Local configuration agreement alone is insufficient.
>
> 2. Every entry path: Examine space initialization, "--space-uuid", control-plane configuration, seeding, rejoining, promotion, offline promotion, legacy adoption, and restored or copied directories.
>
> 3. Fail-closed behavior: A second independent authority must not be allowed to issue overlapping ObjectIDs for the same space under supported configurations.
>
> 4. Authority replacement: Replacing failed authority infrastructure must preserve the original allocation lineage and monotonic counter history, or require a separately approved recovery procedure that proves non-reuse. Never silently initialize a new allocation history.
>
> 5. Independent initialization: Determine whether duplicate space UUIDs can be detected when two authority quorums have never communicated. If detection requires coordination or an external registry, state that explicitly. Do not claim an enforcement mechanism that the architecture cannot provide.
>
> 6. Namespace boundary: AFR-G-01 guarantees uniqueness within a space. Different spaces may have identical ObjectID bytes, so external identity must include the space UUID wherever ambiguity is possible.
>
> Preserve the existing RL-B reproduction and add positive and negative test requirements for the proposed enforcement.
>
> Consult the project corpus and established distributed-systems prior art before proposing new mechanisms.
>
> Authorization boundaries:
>
> - This is approval of the contract direction and docs-only design work.
> - No engine, witness, wire-protocol, or persistent-format implementation is authorized yet.
> - RL-B remains UNRESOLVED until the design and its limitations are independently reviewed.
> - AFR-G-01 remains PARTIAL.
> - The existing witness rollback limitations and F9 requirements remain unchanged.
>
> Bring back the smallest enforceable design, its migration implications, and any decision that requires my approval.
>
> — Owner direction based on Codex review

Context (the coordinator's, not cody's words): the premise was left open as a separate owner contract decision by
`docs/AFR_ROLE_LOSS_RECOVERY.md` section 5 (RL-B, Codex review of #275). The design this direction asks for is
`docs/AFR_SPACE_LINEAGE.md`.

## Recorded status

| Item | Status |
|---|---|
| "One space UUID belongs to exactly one authoritative lease-allocation lineage" as a premise of AFR-G-01 | **ACCEPTED** (contract direction); recorded in the AFR-G-01 row of `docs/SNC_GUARANTEES.md` |
| Permanent ObjectID uniqueness (AFR-G-01 wording) | Unchanged, not weakened |
| Detection and refusal design | Docs only: `docs/AFR_SPACE_LINEAGE.md`, PROPOSED, for Codex review |
| Engine, witness, wire, persistent-format implementation | NOT authorized |
| RL-B | UNRESOLVED until the design and its limitations are independently reviewed |
| AFR-G-01 | PARTIAL |
| Witness rollback limitations, F9 requirements | Unchanged |
