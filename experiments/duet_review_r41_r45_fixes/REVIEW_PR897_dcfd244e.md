# Duet review of #897 at dcfd244e (Rust Stage 4 A1: a Rust standby of a C++ primary), 2026-12-30 ~17:35 UTC: APPROVE (READ, short)
Read rust/src/replica.rs, the receive path:
- S4-2: the buffer is HEADER + 4 x record_size(MAX_PAYLOAD); group() takes one atomic group at a time, refuses a 5th
  record, a record over MAX_PAYLOAD or one that overruns its frame ("bad record from primary"), and waits (Ok(None)) for
  an incomplete one; take() stops while shard.log_full(). So memory is bounded and a group across a frame end ends the link.
- Acks: the Hello is answered only when durable_lsn + 1 >= log end, and acks carry max(durable_lsn, acked), so neither
  names what the disk does not hold and an ack never goes back.
- PROVEN sets the shard's proof only for the current term and only if its first LSN is durable here.
- A newer term is refused (link closed, logged once). PROMOTE, seeding and witnesses are refused by name, per the PR.
Not read: node.rs start-up order, the admin answers, the 12 link cases and the C++-primary tests (reported 21 of 21
planted mistakes caught; not rerun).
