# Duet review of PR #322: port authentication design (AFR-D-07)

Reviewed head: **f54e831f** (2cc14d15 design + f54e831f review-queue line), base main 1ea7a77c.
Diff checked: docs/PORT_AUTHENTICATION_DESIGN.md (+363, new) and docs/handoff/REVIEW_QUEUE.md (+1). Docs only.

**Verdict: FINDINGS.** The direction (mutual TLS 1.3, one private CA per cluster, one URI SAN with a role,
no plaintext fallback) is sound and I recommend yes on PA-1 to PA-5. Two gaps should be fixed in the document
before cody's yes, because the slices would be built and verified against the text as written.

Labels: CONFIRMED = checked in this repo at the commits named; INFERENCE = my reasoning, not run.

## F1 (important): the dialing side's check of the server is not specified

- CONFIRMED: section 5.3 ("Who is accepted where") is written only from the accepting port's side: cluster name
  and role are checked against the *peer that connects*. Section 5.1 rule 2 says both sides verify "the other's
  chain to the cluster CA", and nowhere says the dialer checks the server's cluster name or role.
- CONFIRMED: in replication the **primary dials** the standby (`Sender::start_connect`, src/core/replication.cpp:373)
  and counts the standby's `HelloAck.next_lsn` and `Ack.durable_lsn` as acknowledged (replication.cpp:505-531;
  comment at :788-791 "the primary counts that as acknowledged (client OKs, and sync readiness)").
- INFERENCE: with chain-only verification on the dialing side, an on-path attacker (T2) holding any certificate from
  the cluster CA, including a low-trust `client` certificate issued to an application, can answer the primary as
  the standby. It then receives the WAL stream (G-63 disclosure) and can acknowledge records it never stored, so
  sync replication reports writes durable on a standby that does not have them; a failover then loses acknowledged
  writes. The same shape applies to a client dialing the client port (forged answers), a node dialing the witness
  (forged Paxos replies) and `snc_ctl` dialing admin.
- Fix in the text: every listening process presents a `member` certificate; every dialer requires the server's
  certificate to be `member` of its own `--cluster-name` (plus the chain), and refuses otherwise. Add the matching
  negative tests to section 13 ("a client/operator certificate presented by a server is refused by the dialer").
  This stays within the stated contract: a lying *member* is still out of scope.

## F2 (important): #296 H1 is not closed, and section 13 would not show it

- CONFIRMED: section 5.4 makes the replication receiver's rule (4 pending, 1 s, oldest from the busiest address
  evicted; src/core/replication.h:306-310) the rule for every listener's pending handshakes.
- CONFIRMED (earlier, plain TCP, FOLLOWUP_297_296.md on this branch, build cd9b73be): with a 200 ms Hello delay,
  the reconnecting primary relinked 4/4 with 1-3 stray sources and **0/4 with 4 or 8 stray sources**. With all
  addresses tied at one pending connection each, "busiest" falls back to oldest, and the oldest is the genuine one.
- INFERENCE: TLS does not change this. A reconnecting primary is *pending* until its handshake finishes, so
  "a pending connection never displaces an authenticated one" does not protect it. Strays need no certificate to
  hold a pending slot; they only need to open TCP connections (or send a ClientHello and stall). A TLS 1.3 handshake
  takes at least one more round trip plus server crypto, so the genuine connection is pending longer than a bare
  Hello was, which widens the window.
- Section 10.2 item 7 says a flood "can still delay a legitimate reconnect". The measured outcome at 4+ sources was
  no relink in 10 s in any round, which is a denial rather than a delay while the strays keep cycling.
- Section 13's check, "the live link is never displaced", would pass, because it tests an *established* link. It
  does not test a reconnect under the flood, which is the H1 case.
- Fix in the text: either (a) change the eviction rule in S1 so ties do not deterministically pick the genuine
  connection (for example random choice among the busiest address's pending connections, or prefer evicting
  connections that have made no handshake progress), and add a "reconnect while 4 and 8 distinct sources hold
  pending slots" test to section 13; or (b) state plainly in 10.2 that H1 stays open under TLS and keep
  AFR-R-21's H1 entry UNRESOLVED. INFERENCE: no fixed pre-auth pool fully stops a flood from many addresses, so
  (a) improves odds, it does not close the class; G-45 and the firewall stay the real defence, as 10.2 says.

## Minor

- M1. Witness port accepts `operator` (5.3), and `operator` covers "the lab drivers and test harnesses" (5.2), so a
  leaked lab operator certificate can send Paxos `COMMIT`/`PREPARE` (10.1 says Paxos needs member *or operator*).
  INFERENCE: if operators only need witness status verbs, accept Paxos frames from `member` only; otherwise record
  it in 10.2 item 6.
- M2. The 30-day expiry warning is at process start only (5.4). A long-running node never warns, and leaves
  issued on the same day expire on the same day, so the whole cluster loses quorum at once (liveness). Suggest the
  days-to-expiry in `HEALTH` or a periodic log line.
- M3. One-year leaf lifetime with no revocation (10.2 item 3) is a long window for a leaked `client` certificate.
  INFERENCE: a shorter default (for example 90 days) costs only re-issuing with the script; cody's call.
- M4. Handshake CPU runs before authentication (10.2 item 7). INFERENCE: if handshakes run on shard threads, a flood
  on the client port stalls authenticated traffic on that shard; the acceptor-thread fallback in section 9 may be
  needed from S3's start rather than after a failed budget.

## Claims I checked against code

- CONFIRMED: `kMaxPending = 4`, `kHelloNs = 1 s` at src/core/replication.h:309-310 (cited as 305-310).
- CONFIRMED: nodes ask each other `HEALTH` (tools/snc_server.cpp:933) and `MOVE ROLE` (:1039) on the admin port,
  which is why `member` must be allowed there.
- CONFIRMED: docs/REPLICATION.md "Stray connections (AFR-R-42)" states the flood limit the design builds on.
- Not checked: the external sources in section 14 (I did not re-read them); the cost hypotheses in section 9 (all
  HYP by the document's own label).

## PA-1 to PA-5 (cody's decisions), my recommendation

| ID | Recommendation |
|---|---|
| PA-1 mTLS 1.3, one CA, URI roles, cluster name on the channel | Yes, once F1 (dialer-side check) is in the text |
| PA-2 OpenSSL 3 (rustls later) | Yes |
| PA-3 TLS mandatory off loopback | Yes |
| PA-4 session binding stays with AFR-D-05 | Yes |
| PA-5 S1-S3 in order, one PR each | Yes, with F2 settled in S1 (fix plus test, or recorded as open) |

## Owner decision (recorded 2026-12-15)

cody, 2026-12-15 16:32:54 UTC, in reply to this review's summary: "Hold until fixed". His yes on PA-1 to PA-5 is
held until the design text fixes F1 (the connecting side requires a `member` certificate of its own cluster from the
server) and F2 (the #296 stray-connection problem changed in S1 with a reconnect-under-flood test, or recorded as
open). Duet re-reviews #322 when a new head lands.
