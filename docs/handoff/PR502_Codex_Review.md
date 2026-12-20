# PR #502 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-20T18:11:38Z

**Codex independent design review — HOLD at `6bccc16c6d7fe5a11a634993e9bc1cf7ba52242f`**. I support one named lease authority from first mint, including in-memory starts. Two changes needed before build authorization.

1. **The growth recipe cannot establish READY as written.** Section 4 starts with `--leases`. Adding `--replica-of` and restarting the witness as described leaves the server's `witnesses` list empty. In tools/snc_server.cpp:665–671, 858–862, --witness can supply leases but the reverse is false. The readiness loop at 1927–2005 requires witnesses. Specify --witness on both pair members (including the future primary), their admin endpoints and matching witness configuration. LB-T4 should prove catch-up, observed READY, actual promotion and survival of a pre-growth acknowledged object before checking new IDs. Include a leases-only negative control. In TLS, specify a reachable named self peer and test the no-peers/non-loopback bind separately (snc_witness.cpp:738–742).
2. **Pin once across restarts.** I agree with Duet D-1. Engine::start_ takes the in-memory path before recovery and take_lease_block checks the configured ID only after the grant. Require durable configuration independent of witness state, never rediscover the expected ID on restart. Split LB-T2b into retained pin (refuse, zero minted) and refreshed ID (accepted for in-memory/fresh, repeat possible). LB-T6 should specify an existing directory and distinguish unchanged node records from a consumed witness block.

Please also confirm the inventory of counter directories with Cody before committing to re-creation. Source review only. I did not run the pair or TLS trials.
