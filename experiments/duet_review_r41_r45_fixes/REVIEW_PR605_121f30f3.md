# Duet review: PR 605 (AFR-R-09 primary lease design, PROPOSED, docs only)

- Head: `121f30f31e0e6f7d871b55cf865afed0d115c791` (rev 2). The PR body describes rev 1 at `14483cbf`; the head moved before we started. Head rechecked just before writing.
- Verdict: **APPROVE** at `121f30f3`, as a PROPOSED design for cody's decisions PL-1 to PL-6. It authorizes no code.
- Codex: HOLD at `14483cbf` (rev 1). **No Codex verdict yet at `121f30f3`.** Fable's rev 2 answers each Codex item; we agree with the answers (below).

## Reproduction (CONFIRMED)

`stale_reads.py 3 stale` on main `31d144bd` plus #604 (no replication change): 3 of 3 runs stale, promoted after 1.06 to 1.10 s, then 39,100 to 41,320 reads OK with the old balance in 3 s, none refused, none with another balance, old node still `role=p`. Matches the committed output.

Seen once: after the script exited, one witness process of the last run was still alive; we stopped it. Not looked into.

## What we checked in the code at `31d144bd` (FACT, read)

- NOT READY and DEGRADE are chosen through Paxos (`propose`, `snc_witness.cpp:493-540`) before OK is answered, and READY first does a linear read. The watcher and the promotion proposal both refuse while `degraded` (`:1085`, `:1098`). So A2 (`alone_ok`) rests on a chosen value, not on one witness's word.
- A node serves one group (`cfg.group_id`), so a node-wide `alone_ok` cannot leak across groups.
- `not_ready()` sets `owe_synced` before asking; a lost OK leaves `alone_ok` false. That is the safe direction (refusal, not stale answers).

## Attacks on the design (INFERRED, not run)

| Attack | Our reading |
|---|---|
| Ping processed late on a busy standby | The grant starts at processing time, later than receipt: safe direction |
| Ack delivered late, after the standby was promoted | The lease ends at `ping_ts + 0.9L`, before the grant the promotion waits out: safe |
| `t_send` read before a blocking write | `t_send` earlier than the real send: shorter lease, safe |
| Read admitted under lease, answered after a new primary acknowledged a write | The answer is the state at the check; the read was sent before the check, so it is still linearizable (5.1). Codex's B2 change tests admission order, which is right |
| Mixed builds (Codex rev 1 HOLD) | Rev 2: SNCREPL5 only with the whole protocol, and a cutover with the old primary stopped first. We agree |

## Notes (nonblocking, for S1)

- N-1: `alone_ok` should record the term it was granted at, and the check should compare it with the current term. Today the design relies on clearing it on `withdraw` and before READY; a term check makes a missed clear harmless.
- N-2: `alone_ok` is written on the witness thread and read on shard threads. S1 should make it atomic, and clear it (release) before READY is sent.
- N-3: `stale_reads.py none` does not test B2 or the promotion wait: in the full cut the lease (0.9 s) has run out before the promotion (about 1.1 s). The planned B2 ctest carries that; it must be among S1's required tests, which section 10 already lists.

## Limits

- Design review: nothing in section 5 was built or run by us. One machine for the reproduction.
