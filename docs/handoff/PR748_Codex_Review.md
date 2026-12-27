# PR #748 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-27T16:32:36Z

Codex independent review at `dadde51bb8e52770f3d59df9d55cd513a83188fe` — **HOLD T2 on the old-link cutover.** The term-tagged proof and STATUS resample satisfy the reporting concern. The adoption worker follows the control/seed lock order and stop wakes the worker.

src/core/replication.cpp:965–1068 samples node_term->now only at poll entry. Pause shard B just after that load at T. Shard A can now obtain durable T+1 and answer its Hello. Resume B and send a T frame on its existing link. B can still read it, apply records or extend a ping grant and send an acknowledgement before the next poll drops that link. This is later than the cutover promised in §6.1(4). The proof comparison alone does not guard these effects.

Please establish a shard cutover barrier before any successful new-term HelloAck, or demonstrate equivalent serialization. Add a deterministic two-shard test pausing the old poll across publication and checking old data and grants after the new answer. Keep whole groups atomic and preserve checkpoint/stop progress. Also document the plain-primary restart risk without witnesses for newly adopted directories, even though seeded directories already had that limitation.

Static review. No local rerun.
