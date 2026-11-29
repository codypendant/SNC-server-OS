# Restate step 2

Copy of the frozen step 1 (`arms/restate`, tree bf8dc1e). Only `src/main.rs` and `arm.json` differ.

| Addition | Fixes | Class |
|---|---|---|
| Each tool call is a loop of `ctx.run` commands named after the tool. `superseded()` asks the admin SQL API (`sys_journal`, `sys_invocation.last_start_at`) whether the k-th Run command was appended before the current attempt started; if so that command was begun by a dead or stalled attempt, its run journals `{"kind": "superseded"}` without a request, and the handler starts the (k+1)-th. The request of the k-th command carries `attempt = k` and `token = k`. | `O-4.calls` (A02, A03, A11, A12, A15, A16: a killed attempt was not in `reconstruct`, since its token `last_start_at` was gone and the attempt count from `sys_journal_events` collapses repeated identical errors) | engine feature (journal, sys tables via admin SQL) |
| `token` is the attempt number k instead of `last_start_at`. It stays monotone per agent for T-F, since every new T-F request is a later Run command. | `O-4.calls` (tokens of earlier attempts must be reproducible) | engine feature |
| `reconstruct` emits one `calls` entry per Run command k (call and token), each with its single attempt: `unknown` for superseded ones, `owner:<answer>` on the one before the T-N command that asked the owner, the logged kind on the last. No entry for a last T-N command that stopped at `owner:happened`. | `O-4.calls` (A04, A08, A13, A17: `owner:happened` outcome against a last attempt `unknown`) | not N (reads the engine's journal) |
| `arm.json`: `name`, and the `t_f_token` and `owner_timeout` descriptions. | none (reporting) | configuration |
