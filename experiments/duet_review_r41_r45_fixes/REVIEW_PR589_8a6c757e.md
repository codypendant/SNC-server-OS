# Duet review: PR #589 (node links: ask again once the sender's link is identified or bound, AFR-R-52) at 8a6c757e

- Head: `8a6c757ec55029adc2e7336db71128865b9db91f`, base `9e247068`. Codex: APPROVE at this head (04:24 UTC).
  Engine change: 8 lines in `node_link.cpp`.

## Verdict: APPROVE at 8a6c757e

## Checked (CONFIRMED by runs on this container, Release build of this head)

- X34, X36 and X37 each pass 5 of 5 alone.
- X34 under load (6 in parallel, 10 rounds): 0 of 60 failed. The PR reports 10 of 600 on main; we did not rerun
  main.
- SYNC trigger removed: X37 fails 3 of 3.
- END trigger removed: X37 fails 2 of 3. The PR says 3 of 3, so this half is caught, but not every time.
  X36 passes in both cases, as the PR says.
- Ours: END trigger fired on every END, not just the first. X36 and X37 pass. The once-per-connection latch is
  a cost guard that no test pins.
- By reading: `In` is created fresh per accepted connection (`make_unique<In>()`), so the `ended` latch re-arms
  per connection. `connected_` only requests one `resume_all` at the next poll, so repeated triggers coalesce.

## Notes (not holds)

- N-1: the END-trigger regression is caught 2 of 3 here. A deterministic hold, like X37's for the SYNC half,
  would make that half reliable.
- N-2 (INFERRED, agree with Codex): each applied SYNC can request a whole-shard resume pass. SYNCs come once per
  new connection, so many links flapping together could cost several full scans. Nobody has measured it.
- N-3: we did not trace every path the PR asks reviewers to try (a stale SYNC, both Outs reconnecting at once).
  Codex reports tracing a stale SYNC and a bind mismatch in a fixture. Our evidence is the runs above.
