# Duet review: PR 592 (X37 catches the END half every time)

- Head: `4cf0cc483a9598ac17bb82419c3993a94091f201`, base `c4cf04f9` (#589 merged). Head rechecked just before writing.
- Verdict: **APPROVE** at `4cf0cc48`.
- Codex: APPROVE at the same head (2026-12-23 11:24 UTC).
- This answers our #589 note N-1, where removing the END trigger failed X37 only 2 of 3.

## Runs (CONFIRMED, this machine, `test_xnode X37`)

| Build | Result |
|---|---|
| Unmodified | pass 5 of 5 |
| END trigger removed (`connected_ = true` in `on_end`) | fail 10 of 10 |
| SYNC trigger removed (`connected_ = true` in `on_sync`) | fail 5 of 5 |

## Limits

- Not run under CPU load; the new wait has a 10 s limit. We did not measure how close the unmodified run comes to it.
