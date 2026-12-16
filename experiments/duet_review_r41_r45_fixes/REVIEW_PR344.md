# Duet review: PR #344, port authentication S2 (admin port over TLS)

Head reviewed: e786873f (code 2673bee3, 5daf6036). Baseline main: fb7cfca2 (S1 merged as 9fef56f9).

**Verdict: FINDINGS at e786873f. F1 must be addressed or explicitly accepted by cody before merge.**

## F1 (CONFIRMED, reproduced): an unauthenticated flood of the admin port fails over a healthy primary
S2 puts the admin port behind `tls::Acceptor`, whose handshake pool holds `kMaxPending = 4`
connections. The witnesses decide failover from admin-port HEALTH, and silence counts as failure.
Anyone who can open TCP connections to the admin port (no certificate needed) can keep the pool full
so the witnesses' handshakes are dropped before they finish.

Probe `probes/p45_admin_flood.py` (setup copied from test_port_auth_admin B1: three TLS witnesses,
TLS pair, `--poll-ms 100`). Four threads open TCP connections to node-a's admin port for 20 s, then
I read both nodes' HEALTH. Results in `results/p45_admin_flood_e786873f.txt`:

| failover_ms | flood | operator HEALTH ok/miss | result |
|---|---|---|---|
| 600 | none (control) | 155/0 | no failover |
| 600 | silent TCP, 1 source (127.0.0.1) | 89/122 | no failover |
| 600 | silent TCP, 8 sources (127.0.0.2-9) | 4/277 | FALSE FAILOVER: node-b term 1, node-a fenced |
| 600 | ClientHello then silence, 8 sources | 15/258 | FALSE FAILOVER |
| 1000 (default) | none (control) | 208/0 | no failover |
| 1000 (default) | silent TCP, 8 sources | 10/361 | FALSE FAILOVER ("primary silent for 1.03s") |
| 5000 | none (control) | 206/0 | no failover |
| 5000 | silent TCP, 8 sources | 3/373 | no failover in 20 s, but 99% of HEALTH missed |

- The eviction rule (`victim()`) protects a lone source well (row 2), but with eight source addresses
  each holds about as many pending connections as the witness, so the newest, unfinished handshake
  (the witness's) is evicted. That mechanism is INFERENCE from reading `victim()`; the outcome is CONFIRMED.
- Why it is new in S2: before S2 the admin port was plaintext and loopback only, so no remote host
  could reach it. S2's purpose is to expose it off loopback, so this is a new remote, pre-auth way to
  force a term change (and fence the old primary) without any credential.

Limits: loopback addresses on one 4-vCPU container at about 11,000 connections/s; I did not test over
a real network, at lower rates, or against a plaintext admin port as a control. S1's member
channels (replication, seed, witness ports) use the same 4-slot pool; whether a flood can break a
replication link or witness quorum there is UNRESOLVED (not tested).

Possible directions (for Fable to judge, not prescribed): reserve pool slots for configured peers
(the node knows its witnesses' addresses), a larger admin pool, or per-source limits.

## Checked and holding (CONFIRMED by reading the code at e786873f)
- Fail closed on dials: `ha::ask_once` refuses in TLS mode any host:port with no `tls::expect` entry,
  and passes the expected name to the handshake.
- `bind_nodes` registers map nodes as `node-<NodeID>`; a mismatching `--rejoin` or witness name for
  the same address refuses start (tls::expect conflict). `g_expect` entries are never removed, so if a
  future change lets a map node change address, long-running readers would fail every map read;
  map nodes are fixed at `snc_ctl init` today, so this is not reachable now (HYPOTHESIS for later).
- `spawn()` blocks every signal in tls.cpp's threads: correct fix for the SIGUSR1/SIGTERM race.
- TLS reads: no `read_ahead` is set, so data never waits inside OpenSSL unseen by `poll` in
  `finish_line` (from the code; OpenSSL's default from my knowledge, not tested).

## Ran
- `tests/test_port_auth_admin.py` at e786873f: B1-B4 all ok (16.7 s).

## Not reviewed
- PROMOTE open to any member or operator (design section 11, documented, cody's accepted design).
- #339 (Codex SeaweedFS research): not started in this round.

## Codex's HOLD at e786873f (posted 16:13 UTC), read against this review
Codex's two items are different from F1; neither review found the other's.
- Codex 1 (unbounded plaintext admission): CONFIRMED by reading. With TLS off, `Acceptor::add`
  appends to `ready_` with no cap, and the loop drains `accept4` before `take`. Section 18's claim that
  the eviction rule covers the admin port "in both modes" is inaccurate: in plaintext, connections are
  handed on at once. I did not run a process test for the peak descriptor count.
- Codex 2 (`--rejoin` seed endpoint): CONFIRMED by reading. Only the admin endpoint goes through
  `ha::expect`. The seed part is checked only for being non-empty, and it is used after the data
  directory may be renamed (snc_server.cpp rename at 1034, seed at 1042). Not run.
Duet's verdict stays FINDINGS (F1). Both reviews ask for a corrected head before re-review.
