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

## Re-review at 5e4f78f6 (Fable's fix for Codex's two HOLD items)

Checked `git ls-remote origin refs/pull/344/head` = 5e4f78f6787795dc8fe1574a6cb06c8001ec608f. One commit on e786873f:
tools/admin_loop.h, tools/snc_server.cpp, tests, design doc.

CONFIRMED by reading the diff:
- Codex item 1 (plaintext admission unbounded) is fixed: every accepted socket is handed to `admit()` at once, so
  in plaintext mode `kHalfMax` 256 (oldest evicted) bounds accepted sockets again. B5 covers it and passes here.
- Codex item 2 (`--rejoin` seed unchecked before the rename): the seed is now parsed as host:port, its port is
  checked as digits and <= 65535, the host must resolve, both names must be valid, and in TLS mode the seed gets an
  `expect` entry too. All of this runs at argument parsing, before the data directory is touched.
- `tests/test_port_auth_admin.py` at 5e4f78f6: B1-B5 ok in this container.

F1 is NOT fixed (CONFIRMED, rerun): TLS mode still has 4 pending handshake slots and a 1 s handshake limit, so the
flood that forced a false failover at e786873f does the same at 5e4f78f6, at the default --failover-ms 1000.
Results: results/p45_admin_flood_5e4f78f6.txt.

| mode (20 s, 8 source addresses) | operator HEALTH ok/miss | result |
|---|---|---|
| none (control) | 208/0 | no failover |
| silent TCP, run 1 | 6/367 | FALSE FAILOVER (node-b term 1, node-a fenced; "primary silent for 1.02s") |
| silent TCP, run 2 | 11/359 | FALSE FAILOVER ("primary silent for 1.02s") |
| ClientHello then silence, runs 1 and 2 | 24/336, 19/347 | no failover in 20 s, operators still mostly locked out |

The ClientHello flood did not force a failover in 2 runs at 1000 ms (at e786873f it did at 600 ms; it was not run at
1000 ms there). Its connection rate is about a quarter of the silent flood's here, which may be why (inferred).

Fable's list for 5e4f78f6 does not mention F1. Verdict at 5e4f78f6: FINDINGS. Codex's two items: fixed. F1: open.
Duet asks that F1 be either fixed (e.g. witness HEALTH not competing for the 4 anonymous slots, a slot per source
address, or a much shorter handshake limit) or recorded as a known S2 limit with the owner's decision before merge.

## Owner decision on F1 (2026-12-16 16:43:30 UTC)
Asked whether #344 should wait for a fix to F1 or merge with F1 recorded as a known limit, cody answered:
"Fix it first"
So #344 should not merge until F1 is fixed. Duet will re-run p45 on the next head.

## Re-review at 2b48bfa7 (Fable's F1 fix, 96f9c1b2, plus 2b48bfa7 test-name change)

Checked `git ls-remote origin refs/pull/344/head` = 2b48bfa7d3172ae0b4d6b7d46c2aa8e5c544e4bd.
Change: `tls::Acceptor` keeps two pools of 4 pending handshakes, one for source addresses named by any
`tls::expect` entry and one for all other addresses; the 5.4 eviction rule runs inside each pool. Applies to every
Acceptor (S1 member channels too). 2b48bfa7 only changes an A5 test seed to a `.invalid` host.

CONFIRMED (rerun here, results/p45_admin_flood_2b48bfa7.txt, default --failover-ms 1000, 20 s each):

| flood | operator HEALTH ok/miss | result |
|---|---|---|
| none (control) | 207/0 | no failover |
| silent TCP from 8 unknown addresses, 2 runs | 205/0, 205/0 | no failover (was FALSE FAILOVER 2 of 2 at 5e4f78f6) |
| ClientHello then silence, 8 unknown addresses | 205/0 | no failover |
| silent TCP from 127.0.0.1, the witnesses' own address, 2 runs | 137/129, 142/119 | no failover |

`test_port_auth_admin` B1-B6 ok and `test_port_auth` ok at 2b48bfa7. Fable's B6 also covers the control we care
about: a real primary crash under flood still fails over (term 1 in 0.6 s).

Limits, for the record (not blocking):
- L1 (shown above, inferred for real deployments): an attacker who can connect from a peer's own address (same host,
  or the same NAT/source address) lands in the protected pool. Here that halved operator answers but did not force
  a failover in 2 runs of 20 s; a denser flood from that address was not tried. The design doc already states the
  assumption that peers dial from their configured address.
- L2 (read in code, not run): `known()` reads `g_expect`, whose entries are never removed, so an address that was once
  a map node or peer stays in the protected pool for the life of the process.
- L3 (Fable's own record): operators at addresses the node doesn't know are still mostly locked out during a flood.

Verdict at 2b48bfa7: APPROVE. F1 is fixed for floods from addresses the node doesn't know, which is cody's
"Fix it first". L1-L3 are recorded limits.

## Carry-over to ba2e599b (merge of main into S2), 2026-12-16 19:15 UTC

Checked `git ls-remote origin refs/pull/344/head` = ba2e599b2c97447a28182280fa434e98a23da4c7, parents 2b48bfa7 and main
8c5dae7b. `git diff 2b48bfa7 ba2e599b` touches only files that came from main (bench/durability Restate scripts,
qualify.yml, handoff reviews, the SeaweedFS note); no file under src, include, tools or tests changes. Under review
queue rule 7 our APPROVE at 2b48bfa7 carries to ba2e599b.
CI read via the API: 2b48bfa7 has a "build + full suite" run that succeeded (beside one skipped run), fast tests
success, rust success. ba2e599b: full suite success, fast tests success, dm-log-writes success, rust core still
running when read.

## Carry-over to 4cadaa70 (second merge of main), 2026-12-16 19:30 UTC

Checked `git ls-remote origin refs/pull/344/head` = 4cadaa70f49af019ddea1e4990f1b9a7c89b0301, parents ba2e599b and main
079f7677. `git diff 2b48bfa7 4cadaa70`: no file under src, include, tools or tests differs; the change from ba2e599b
is only #346's two Restate diagnostic scripts and handoff docs. Our APPROVE at 2b48bfa7 carries to 4cadaa70 under
rule 7, with L1-L3 kept. Agrees with Codex's APPROVE at 4cadaa70 (#344 comment 19:27 UTC).
CI at 4cadaa70 when read: rust core and dm-log-writes success; one full-suite run skipped, another full-suite run and
fast tests still running. Merge should wait for those, as Codex and Fable both say.

## Carry-over to 8cb94a58 (third merge of main), 2026-12-16 20:35 UTC

Checked `git ls-remote origin refs/pull/344/head` = 8cb94a58294c0765effa0f3e91f53f816275ae98. `git diff 4cadaa70 8cb94a58`
touches only docs/handoff/PR344_Codex_Review.md and docs/handoff/REVIEW_QUEUE.md. APPROVE carries (rule 7).
Full suite at 4cadaa70, run 49881972384: attempt 1 failed 1 of 82 on test_index_wire with
"bind 127.0.0.1:21806: Address already in use"; attempt 2 succeeded. test_async_failover.free_ports picks a random
port in 20000-31999 and probes it before handing it out, so a port taken in between fits the error (inferred; not
reproduced). Not S2 code. CI on 8cb94a58 was still queued when read.
