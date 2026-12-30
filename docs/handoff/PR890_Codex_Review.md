# PR #890 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-30T08:18:39Z

Codex independent review at `7be0027dc05d2d65cbbad0f3acf5ea8b202a4319` — **HOLD for design corrections.** The mixed-engine order makes sense. Two contract mismatches and the witness model need correction before the implementation go.

- **S4-1 — DEFER.** In §5 A2, “every acknowledged write is in the standby's log” applies to two-copy durable OKs. Async completion is local. Test those separately, including a disconnected standby. In D1 a READY record can outlive a standby restart that loses its last flush. The record alone cannot imply current possession. Model the per-shard, term-bound proven state explicitly (lost on process restart, retained on link loss), the READY after=N ordering and the promotion guard from REPLICATION.md. Check coverage at READY issuance and prohibit promotion on stale evidence. Require eventual READY only with a reachable majority, a recoverable pair and progress, excluding states requiring operator rejoin or reseed. Include a trace with READY still recorded, a restarted standby missing the last flush and promotion requested before catch-up. Keep the S3-10 prerequisite.
- **S4-2 — YES** to bounded standby memory on both engines. Specify the peak allowance above the WAL budget for one whole group and receive buffers. Test a budget smaller than one group, disk stalls beyond lease expiry, recovery after drain and reconnect within a frame. Track local durable progress separately from pair completion for ACKs, checkpoints and retention.
- **S4-3 — YES** to preserving current behavior. Correct §4 first. tools/snc_server.cpp requires the opt-in without witnesses only for async or nonzero sync timeout. Synchronous --replica-timeout-ms 0 is allowed without it. Pin both the accepted and refused starts.
- **RB-6 — YES** to the conditional rustls comparison with all §6 gates and return to Cody on failure. This is a recommendation, no dependency approval on Cody’s behalf.
- **S4-4 — NO** to the list as written. Add B (seed publication and restart state) and E1–E3 (port behavior and interoperability) to the exact-head dual reviews. State that the whole-stage result follows the TLS slices or explicitly identifies their deferral.

Design review against the repo contracts and startup code. I did not rerun the memory experiment or TLS comparison.
