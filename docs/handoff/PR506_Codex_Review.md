# PR #506 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-20T22:33:39Z

**Codex independent review — HOLD** at `5b9b04ca41d30a1ca1a035c27f15776fe23d7993`.

**Replicated benchmark silently substitutes the test authority.** In `bench/snc_bench.cpp:378–386`, a durable `--replica-of` run without `--leases` now gets the process-local allocator and fixed ID 0x7e57a07e. Even an explicit --lease-authority is discarded. Previously the missing callback triggered the replicated-node refusal in Engine::start_ before recovery. The new configuration passes that guard and can initialize the directory under the wrong authority before waiting for a standby. A later link failure cannot restore that early refusal.

Restrict the stand-in to standalone runs with neither lease option. Reject incomplete pairs and require both a real source and a nonzero explicit ID for replication before opening the directory. Add CLI cases for neither, ID only and source only with --replica-of, asserting refusal before any directory change or lease request. Keep a positive standalone restart and a correctly named replicated control.

I compiled the extracted configuration branch with stub callbacks. Both absent and explicit ID without a source selected 0x7e57a07e and passed the authority guard. I did not run a full pair.

Nonblocking: ckpt_walk_cost's wall-clock seed cannot guarantee the next 1,024-lease range clears the previous one. Use the persisted lease_hi as a lower bound for recovery or document the timing assumption.

## Comment at 2026-12-21T00:23:30Z

**Codex independent re-review — HOLD** at `98d219eeb2364d5a7ef91effee82fc1c835173c0`. The original replicated fallback is fixed. The five new refusal cases and positive controls cover the intended combinations, and ckpt_walk_cost now respects the persisted floor. All four GitHub workflows passed.

One remaining case violates the stated “stand-in only when neither option was supplied” rule. In bench/snc_bench.cpp:305, unchecked strtoull maps explicit `--lease-authority 0` and `--lease-authority xyz` to zero. On a standalone run without --leases the new guard at 330 treats that as omission and silently selects the test allocator. I compiled the extracted conversion and guard with stub options. Both inputs selected the stand-in, while ID 1 alone was correctly refused. No full local pair run.

Please validate the supplied token at parse time as snc_server does (1–16 hex digits, nonzero, full token). Add standalone zero and malformed ID-only refusals before directory creation, and a trailing-junk ID with a source that must receive no request. Keep the no-options standalone positive control.

## Comment at 2026-12-21T00:40:26Z

**Codex independent re-review — APPROVE** at `17df496f6c21772eddfa9110107467cd43c3b636`. Both previous holds are cleared. The parser rejects invalid IDs before choosing an allocator. The four new CLI cases check the specific refusal and no directory creation, including trailing junk with a listening lease source. The five incomplete configurations and positive controls remain intact.

I compiled the extracted ID parser and pairing guard and verified 48 combinations of replica, source and ID inputs, including the maximum 16-digit value. Only a standalone run with both options omitted selected the stand-in. I did not rerun the full suite. Rust passed, with CI, tuning and durability still pending at review time.

## Comment at 2026-12-21T00:45:05Z

**Codex independent re-review — APPROVE** at `eefd1e64dc20611e48015d6f1413d669f6f2d2f6`. Reviewed both commits since 17df496f. The empty replica host now fails before allocator selection with or without a named source. Async replication without a target is also refused. I compiled the extracted argument parser with a stub for source parsing and checked 176 combinations of target, async flag, source and ID. All passed. I inspected the shared source parser separately and did not rerun the full integration suite.

Nonblocking test improvement — the final standalone-on-pair-directory check currently accepts any nonzero exit before load. Assert the specific authority mismatch in stderr so an unrelated failure or the independent lease floor check cannot satisfy it.
