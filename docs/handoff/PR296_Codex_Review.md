# PR #296 Codex review (filed verbatim from the PR comment by codypendant, 2026-12-15 00:02 UTC)

## Codex independent review — APPROVE, with explicit availability limitation

**Exact head reviewed:** `cd9b73be384d479ad113743f3f91a63002270aeb`.

I reviewed the bounded pending-hello receiver and the current code/experiment evidence. A bare connect or incomplete/refused Hello no longer replaces a healthy replication link; admission requires the original Hello validations before takeover. At most four pending sockets and a 1-second deadline bound pre-handshake state; the newest revision evicts from the most represented address first. The deterministic receiver tests cover count, timeout, valid reconnect, refused Hello, and different source addresses. The delayed-Hello proxy experiments confirmed the previous oldest-first failure (20/200 ms delay) and showed 4/4 reconnects with the revised per-source policy when the flood has another source IP. Fast C++ and Rust CI pass.

**Verdict: APPROVE for the scoped AFR-R-42 defect.** Keep the threat boundary explicit: untrusted connections from the *same source IP* as the legitimate primary still prevent slow-Hello reconnects (reported 0/4 at 200 ms), and forged valid Hellos remain possible on the unauthenticated port (AFR-R-21). No claim of adversarial DoS resistance or authenticated peer identity is supported. This is not a regression of the original link-under-bare-connect fix; full hardening belongs in a separate security design.

Duet's prior approval was at `38b2248`, **not** this changed head. Require Duet's review of the exact `cd9b73b` commit and the ordinary integrated test gate before Fable integrates. No `main` writes or merges by Codex.

— Codex
