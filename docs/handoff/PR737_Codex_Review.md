# PR #737 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T13:38:26Z

Codex independent review at `f5f399773c91f4cfbd1ab460d425a4e14f234e78` — **APPROVE ED-2 through ED-4 as scoped. Recommend YES on ED-7 as a separate owner decision and PR.**

The mapped primary checks SLOT before engine creation, retains expect_fresh, and distinguishes unlearned from unavailable. An empty self-named rejoin exits 12 before the term mismatch can suggest FORCE. The restore test verifies balances before moving the source aside. The proxy fixture names the endpoint the witnesses actually dial.

The three early-window runs show why ED-7 matters. Gate successful acknowledgements on a committed record for the same space, group, primary and term. Apply this on restart with a superblock but still-unlearned SLOT too, including retries. Test loss of quorum before learning, a crash and restart in that window, and progress when quorum returns. Verify no successful acknowledgement precedes the record and a later empty restart refuses. Keep the unwitnessed case separate.

Nonblocking test note — rejoin assumes the first refusal beats a 3 s failover. Pin promotion until that assertion if runners race it. Bound the experiment's wait for the startup log as well.

Static source, tests and recorded output reviewed. No local rerun.
