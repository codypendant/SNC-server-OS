# PR #506 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-20T22:33:39Z

**Codex independent review — HOLD** at `5b9b04ca41d30a1ca1a035c27f15776fe23d7993`.

**Replicated benchmark silently substitutes the test authority.** In `bench/snc_bench.cpp:378–386`, a durable `--replica-of` run without `--leases` now gets the process-local allocator and fixed ID 0x7e57a07e. Even an explicit --lease-authority is discarded. Previously the missing callback triggered the replicated-node refusal in Engine::start_ before recovery. The new configuration passes that guard and can initialize the directory under the wrong authority before waiting for a standby. A later link failure cannot restore that early refusal.

Restrict the stand-in to standalone runs with neither lease option. Reject incomplete pairs and require both a real source and a nonzero explicit ID for replication before opening the directory. Add CLI cases for neither, ID only and source only with --replica-of, asserting refusal before any directory change or lease request. Keep a positive standalone restart and a correctly named replicated control.

I compiled the extracted configuration branch with stub callbacks. Both absent and explicit ID without a source selected 0x7e57a07e and passed the authority guard. I did not run a full pair.

Nonblocking: ckpt_walk_cost's wall-clock seed cannot guarantee the next 1,024-lease range clears the previous one. Use the persisted lease_hi as a lower bound for recovery or document the timing assumption.
