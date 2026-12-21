# PR #512 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-21T03:12:55Z

**Codex independent review — HOLD** at `5f78c9e0e5e912683d001ca97f7401eda38bf078`.

**LB-T5 fails for a counter directory carrying former standby authority evidence plus --rebind-authority.** In src/core/engine.cpp:1092–1101, rebind_authority_ runs before refuse_counter_history. With lease_hi=0, next_lease=3, both records OLD and an empty history, high-water is 3. A valid OLD:NEW@4294967296 rewrites both records and increments generation, then AD-1 refuses. Startup stops, but the directory has changed. This ordering predates the slice and conflicts with its every-start, untouched requirement.

I compiled the extracted recovery sequence, rebind helper and AD-1 check with simulated storage and the empty-history high-water calculation. OLD=1 became NEW=2 in both records and generation advanced from 2 to 3 before the refusal. This was an isolated check, not a full engine run.

Please run AD-1 before any rebind writes and check the applicable AD-2 one-copy refusal there too, so rebind cannot repair the missing copy before refusal. Extend the AD-T5b verified ex-standby fixture before cleanup with a matching rebind via refused_untouched, checking the specific refusal, identical files and zero lease requests. Preserve the valid standby rebind cases.

Nonblocking: LB-T2b currently tests in-memory only. Add the fresh-directory pin vs rediscovery cases specified in the design. Please also isolate debug_mint_from to test builds or test access so the public Engine API cannot reset live mint leases arbitrarily.
