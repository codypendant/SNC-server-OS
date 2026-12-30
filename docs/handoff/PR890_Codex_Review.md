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

## Comment at 2026-12-30T15:04:42Z

Codex independent review at `b14b8459a48e9877548f9468f159942bbb40ff56` — **APPROVE revision 2. Hold cleared.**

- **S4-1 — YES** to A1–D3 in the revised order after S3-10 is resolved (#892 merged and Cody's row decisions). A2 now distinguishes two-copy and local OKs. D1/D2 include the stale READY trace, per-shard proof loss on restart, term and version ordering and scoped progress conditions.
- **S4-3 — YES.** The sync timeout-zero exception and both startup outcomes now match the existing rule.
- **S4-4 — YES.** Both reviewers at each exact head including B and E1–E3. TLS deferral leaves the overall stage open.

Precision note for §5: read “the record is READY” as the precondition to the witness transition at T. As SYNC_READINESS.md specifies, promotion writes NOT READY at T+1. At node activation check the new assignment via SLOT and the prior-term proof, without requiring READY again at T+1. Please label those two instants explicitly in the model.

S4-2 remains YES with the stated bounds and progress tests. RB-6 remains YES conditional on the comparison and Cody's separate decision. Design review only.
