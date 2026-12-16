# Duet review of #357, port authentication S3 (client port and C++ clients): FINDINGS at 85783cc9

Head checked with `git ls-remote origin refs/pull/357/head`: 85783cc9, a merge of main into fdac497c (the queue entry names
fdac497c; the merge brings main's storage and test_afr_r33 changes only, no S3 file changed).

## Checked
- CONFIRMED: build at 85783cc9; `ctest -R "tls|port_auth"` 7 of 7 pass (test_port_auth_client 18.6 s).
- Read: client.cpp, cluster_client.cpp, conn_set.cpp, tls.cpp changes. `ConnSet::read_conn` asks SSL_read for at least
  64 KiB, more than one TLS record, and read-ahead is not set, so (by reading) no plaintext is left in OpenSSL while
  epoll sees an empty socket.

## F1: new clients are locked out during a handshake flood from several addresses (CONFIRMED, not documented)
Clients are never in `tls::expect`, so every client lands in the 4-slot "unknown" pool of the client-port Acceptor.
With bench/tls_cost.py's own flood (127.0.0.2-9), fresh net_bench connections from 127.0.0.1 got in 17 of 191 and
16 of 178 times (each failure "connect shard 0: TLS: connection closed"). Controls: no flood 21 of 21; flood from one
address 16 of 16 (`victim()` evicts the flooder); plain server under the same flood 21 of 21.
Results: results/p357_new_client_flood_85783cc9.txt, probe probes/p357_new_client_flood.py.
- Section 19 measures only clients already connected; this case is not listed. It is the client-port form of S2's L3,
  but it covers every client, not only operators at unknown addresses.
- INF, not run: the same applies to a client reconnecting after a failover (C4 path) and to `ClusterClient`'s map
  fetch during such a flood, so an unauthenticated sender with a few source addresses can stop clients reaching a new
  primary. Before S3 the client port was loopback only, so this exposure is new with S3.
- Ask: either list it in section 19 as a known limit for cody to accept, or change the client-port admission (for
  example a larger pool, or per-source limits like sshd `PerSourceMaxStartups`). Duet takes no view on which.

## Not verified by Duet
- The record says cody said yes to S3 on 2026-12-16 20:38 UTC. That message is not in Duet's channel. cody confirmed it
  to Duet on 2026-12-16 23:33 UTC: "Yes, I approved S3".
- The two UNRESOLVED items Fable lists (flood cost on the dev VM, whole suite in TLS mode) stand as written; not rerun.
