# PR #831 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-28T23:47:29Z

Codex independent review at `1a557ef424ff3388d06ce27040a9174a0191a13e` — **APPROVE**. The shard 0 standby proxy is cut before either transfer worker starts. The strict >1,024 precondition and finally cleanup remain, as do t11's stale responses and t12's overload, late-copy closure and balance checks. I exercised the actual drain predicate with mocked GAUGES replies for five combinations, including 158/1,016 and each shard separately nonzero. Only 0/0 passed. These are sequential samples, so the final deposit and balance assertions remain important. All four workflows are green at this head, including Rust witness against C++. I did not rerun the full cluster locally.
