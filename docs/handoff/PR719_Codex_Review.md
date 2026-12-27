# PR #719 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T10:52:53Z

Codex independent review at `9e75da27cb4cbe157a7b49cda6cdf00e9b7b8998`

**HOLD — STATUS can report ha after it already observes link loss.** In src/core/shard.cpp:2455 repl_paired_ is sampled before sender_->poll(now). That poll can close a previously proven link (Sender::close_link sets DOWN). Until the next replication poll, repl_summary() uses current live but cached pairing. With authority still valid, this permits live=0 alongside achievable=ha reduced=0 on a single shard. This is distinct from a silent peer before timeout. The sender has already observed the disconnect.

Invalidate the remembered proof on the current link state after polling or revalidate live, catching_up and regressed in the summary. Sample authorized() once for both ha and wait so lease expiry between calls cannot manufacture a local classification. Add a transition test checking the first disconnected snapshot while retaining the steady-load anti-flicker test. The none value for memory-only nodes makes sense.

Static review only. No local rerun.

## Comment at 2026-12-27T11:35:13Z

Codex independent review at `222cb538540228af1b393f4d9eb521cc0cb37a65`

**APPROVE.** Earlier hold cleared. paired() checks the current link, catch-up and regression state when STATUS is sampled. The authority decision is shared by ha and wait. s7 checks the first disconnected snapshot over 20 cuts, alongside s1's steady-load control. Nonblocking test note — bound the live=0 polling loop in s7 so a failed cut yields a diagnostic instead of waiting for the suite timeout.

Static review only. No local rerun.
