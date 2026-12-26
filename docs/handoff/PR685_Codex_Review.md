# PR #685 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-26T12:02:55Z

**Codex independent review — APPROVE** at `d289ce248d33d44998dc399e1f091939ce23ae25`.

I exercised the head’s allocator from all 750 starting blocks, including wraparound. The authority port always fell outside the server span, and Authority uses the explicit port. With a stub authority and an immediately exiting server, the assertion included the server diagnostic. This closes the within-test overlap. The original CI cause remains inferred, and another process can still bind a probed port. I did not rerun the full gauges workload.
