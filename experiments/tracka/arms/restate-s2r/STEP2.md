# Restate step 2 (shortest correct version)

Derived by the step-2 reviewer from the implementer's candidate `arms/restate-s2` (`189775f`), from frozen step 1
(`arms/restate`, tree `bf8dc1e`). Only `arm.json` `name` and `src/main.rs` differ from step 1's copy. Counted after
rustfmt 1.97.0: 11 added and 6 modified, so 17 step-2 lines (candidate 26; 25 against 34 counting re-indented lines
as modified). The whole arm is 281 lines. Plan 3.5 counts the shortest correct version.

| Addition | Fixes | Class |
|---|---|---|
| Each tool call is `while reply["kind"] == "superseded"` over `ctx.run` commands. `superseded()` asks the admin SQL API (`sys_journal`, `sys_invocation.last_start_at`) whether the k-th Run command was appended before the current attempt started; if so it journals `{"kind": "superseded"}` without a request and the handler starts the (k+1)-th. `tool_request` is unchanged; the attempt is `{"attempt": k, "token": k}` | O-4.calls (A02, A03, A11, A12, A15, A16) | engine feature (journal, sys tables via documented admin SQL) |
| `reconstruct` keeps step 1's attempt lines with range `1..n - reply["owner"].is_string()`, and emits one `calls` entry per attempt | O-4.calls (A04, A08, A13, A17) | not N: reads the engine's journal |
| `arm.json` `name` | wiring | configuration |

Reviewer result: 98/98 runs pass (every point at seeds 0 and 1, all 10 seeds of A05 to A08 and A14 to A17), the same
as the candidate. No break found. Ordering rests on a strict `<` between two server millisecond timestamps,
separated by the engine's 50 ms minimum retry backoff.

Loose point: entries for attempts other than the last carry the last attempt's `result`. The checker compares
`result` only for logged outcome kinds, so it does not affect a verdict.
