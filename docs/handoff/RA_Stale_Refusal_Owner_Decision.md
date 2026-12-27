# Owner decision: a primary without authority refuses nothing but with E_STALE (RA-1 to RA-6)

- **Owner:** cody, project chat, 2026-12-27 19:04:16 UTC. Verbatim: **"Yes."**
- **Answering:** the coordinator's post of 19:04:08 UTC, which put RA-1 to RA-6 of `docs/AFR_STALE_REFUSAL.md` (#760 at
  `a78dc259`) with the answers of the coordinator, Codex (#760 comment 8128110017) and Duet (`f14548c2`), and ended "If you
  agree with all six, a "yes" is enough."

| # | Question | Decision |
|---|---|---|
| RA-1 | Record the defect as AFR-R-61 | **Yes** |
| RA-2 | A node checks that it still has authority before it gives any answer | **Yes** |
| RA-3 | No client change; correct the retry texts, for synchronous pairs with witnesses | **Yes** |
| RA-4 | Roll out standby first, then primary | **Yes** |
| RA-5 | Pairs without witnesses, or async | **Deferred** |
| RA-6 | Build go, one C++ PR | **Yes** |

**As the post stated it**
- No witness, wire, disk or flag change; each node can be upgraded on its own.
- The build PR gets Codex, Duet and the owner's merge tap.
- An older unanswered copy that might run after its resend was refused is tested in the same build, and the retry docs
  promise nothing about it until then. Result: it does run (AFR-R-62). No fix for it is decided.
