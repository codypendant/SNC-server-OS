# Duet review: PR #790 (Rust behaviour list rows, PR 778) at 2ae5aa71

- Head at start and end: 2ae5aa712e7b1317b4b78c8f2b6cb8290d7ba459. Merges cleanly with main 2654c61a and 6a3e4203.
- Codex: no "Codex independent review" comment on #790.
- Verdict: APPROVE 2ae5aa71.

## Ran
- rust/parity/extract.py (the CI check) at 2ae5aa71: "2702 rows, 0 problems". Same after a local merge with main 2654c61a
  (in /tmp/duet783/w790m, never pushed): 2702 rows, 0 problems; --count matches the doc table (stage 3 450, none 436, 362 contract).

## Read (rows that change other than file:line, vs merge base; C++ at 74b8506d)
- contract.server.sequenced.newest-connection: matches Shard::newest_connection (shard.cpp 1348) and server.cpp 143: conn numbers
  are per ConnSet in accept order (net.h 65, conn_set.cpp 119); lower number -> close(c) with no answer; equal or higher runs and
  becomes newest; map is in memory (empty after restart); only recorded when !standby and find_session() holds the session;
  writes in a session not held are refused elsewhere (replay_if_seen comment), so "a sequenced read ... runs from any connection"
  is right. Not stated (fine): the close drops the connection's other in-flight answers too.
- contract.client.standby-skipped, status.client.is_primary, text.client.no-primary (3 places): match client.cpp ask_role /
  is_primary / open(): DELETE with no target on every shard link when sessions are on; accepted statuses exactly
  E_NOT_FOUND, E_MOVED, E_MIGRATING, E_OVERLOADED; standby and withdrawn -> refuse_standby -> skipped; unauthorized primary:
  remove() gives E_MOVED for a foreign slot and pending_refuse E_OVERLOADED before run()'s E_STALE. Removed rows (open's
  E_STANDBY/E_STALE, "a standby", "probe") are gone from client.cpp.
- contract.shard.authority.before-load, check-order.authority-first, create.near-remote-sequenced: match execute(), create(),
  remove(), send_request() (ring E_OVERLOADED, E_NO_MEMORY for ext alloc) and owner_refuses() (no authority check) at 74b8506d.
- contract.snc_server.start.empty-primary "followed if it serves at the recorded term": matches snc_server.cpp ~1316
  (peer_primary && peer_term == rec_term, else exit 6).
- No row found that misstates C++.

## Not run
- Any engine test; the rows are text.
