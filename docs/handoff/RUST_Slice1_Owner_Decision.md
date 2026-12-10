# Owner decision: start the Rust-native engine core (slice 1)

- **Date:** 2026-12-10 00:51:49 UTC
- **Decided by:** cody, in the project chat
- **Recorded by:** Claude (Claude Code), 2026-12-10

## What cody said (verbatim)

00:12:10 UTC: "what do you think about going ahead and porting everything over to Rust now and continuing the
research in Rust?"

00:15:28 UTC, after the coordinator recommended a small ground-up core instead of a port: "No, I'm not talking about
porting it now. I know we're still doing some tests. And yes, we were going to write Rust from the ground up. I didn't
mean port it literally. [...] We're writing ours from the ground up. It's not going to be a port."

The coordinator then asked: "Say go and I'll treat that as lifting both [the 2026-12-07 build pause and the 'no Rust
before the readiness review' clause] for this slice and start it alongside B1."

00:51:49 UTC: "Go."

## Reading (the coordinator's, as told to cody)

- Lifts the 2026-12-07 pause on new builds and the Timing clause of `docs/adr/SNC-ADR-RUST-001.md` **for this slice
  only**: one shard, execute, WAL with acknowledgement after durability, crash recovery, a differential test against
  the C++ engine, crash and recovery tests.
- Does not accept or freeze any contract, change R2′/R9/D-06, authorize replication/HA, new production dependencies,
  wire-format changes or R640 runs. B1 continues separately on the C++ engine.
- Later slices are proposed in the slice's PR and built only after review.
