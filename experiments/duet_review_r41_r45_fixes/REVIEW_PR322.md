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

# Re-review at revision 3, head 46803f7a (2026-12-15)

Commits since f54e831f: ba8af2c9 (rev 2, Duet F1, F2, M1-M4), 3c2d487a, b10c1208 (rev 3, Codex C1-C3), 46803f7a.

**Verdict: FINDINGS, one item (F3).** F1 and the minors are fixed. F2 is handled honestly, but the new eviction
rule loses a protection the code has today. It's a small text change.

## Status of the earlier findings

- **F1 fixed.** 5.3 "Dialing side": every dialer requires chain, validity, same `--cluster-name`, role `member`,
  and the expected member name where the configuration gives one; section 13 adds the negative tests (client,
  operator, foreign-cluster and foreign-CA certificates presented by a server are refused, nothing counted).
  Codex's C1 (credit quorum votes by verified name) goes further than I asked; I found no problem with it.
- **F2 handled, H1 recorded as open.** The design now separates the two timing cases: prompt first bytes
  (expected closed, to be shown by an S1 test with a negative mutation) and a delayed first byte, my measured H1
  case, which stays UNRESOLVED under AFR-R-21 (5.4, 10.2 item 7). That is option (b) of my F2 plus part of (a).
- **M1 fixed** (acceptor verbs `member` only), **M2 fixed** (`cert_days` in HEALTH/STATUS, daily log), **M3** moved
  to cody as PA-6 with a reason (no live reload, so each renewal is a restart and, for a primary, a failover). I agree
  with keeping 1 year for now. **M4 fixed** (handshakes on a non-shard thread from S1).

## F3 (new): the new eviction rule lets one host lock a reconnect out, which today's rule prevents

- CONFIRMED (code, origin/main 1ea7a77c, `Receiver::poll`, src/core/replication.cpp:791-801): when the pool is full,
  the victim is the oldest connection of the address holding the most, counting the new connection's address. Bytes
  sent play no part.
- CONFIRMED (run, main 8791d61c, `probes/p42_byte_src.py`, results/p42_byte_src_main8791.txt): with strays from
  **one** address that each send one byte and then stay silent for 1.5 s, the primary relinked **4/4** with its Hello
  at once and 4/4 with it delayed 200 ms. With four such addresses: 1/4. So today one host cannot keep the primary out,
  byte-sending or not.
- Rev 3, 5.4 rule 3: "if every pending connection has sent something, close the new connection instead."
- INFERENCE: under rule 3, one host that opens 4 connections and sends one byte on each fills the pool with
  byte-senders. The reconnecting primary, from another address, is then the new connection and is closed at accept,
  every time the flood keeps the pool full. That is the single-source case #297 closed, reopened. It is not covered
  by 10.2 item 7, which speaks of a flood "from many addresses" only implicitly, and section 13 records the
  byte-sending flood as "the stated limit, not as a pass", so S1 would ship the regression with a passing suite.
- Fix in the text: keep today's busiest-address rule as the first criterion and use silence only to choose within
  it. For example: count per address including the new connection; take the busiest address; if the new
  connection's address is not the strictly busiest, close a pending connection of the busiest address, a silent
  one first, then the oldest; refuse the new connection only when its own address is the busiest. Add a section 13
  test: one source sending one byte per connection, the primary relinks in every round (passes today). The
  many-address, byte-sending case then stays the stated limit, as written.

## Checked against code at revision 3

- CONFIRMED: `serve_pending` runs before `accept` in `Receiver::poll` (replication.cpp:783), so a genuine dialer's
  bytes that have arrived are read before an eviction choice. The new rule should keep that order; worth one line in
  5.4.
- Not checked: the new FACT citations for Paxos (`tools/paxos.h:285-297`, `:452-457`), `snc_witness.cpp:591-650`,
  `snc_ctl.cpp:3-34` and the connect-path list in 5.7; Codex raised and Fable checked those.

## PA decisions at revision 3

| ID | Recommendation |
|---|---|
| PA-1 | Yes. F1 is in the text |
| PA-2, PA-3, PA-4 | Yes |
| PA-5 | Yes, once F3 is fixed in 5.4 and its test added to section 13 |
| PA-6 (new) leaf lifetime | 1 year until live reload exists, as Fable recommends |

cody's hold (recorded above) asked for F1 and F2 fixed. My suggestion: F1 and F2 are met; hold until F3 is fixed,
since it's a one-paragraph change and the regression would otherwise be built in S1.

# Re-review at revision 4, head 5f6dbe3a (2026-12-15)

Commits since 46803f7a: 9c3639f1 (design rev 4, Duet F3) and 5f6dbe3a (review queue). Diff: 5.4's eviction rule,
the 10.1 H1 row, 10.2 item 7, one new section 13 test, the section 16 record line. Nothing else changed.

**Verdict: APPROVE at 5f6dbe3a** (design text only; implementation, OpenSSL and each slice still need cody's yes).

- **F3 fixed.** Rule 2 keeps today's criterion (busiest address, counting the newcomer's address); rule 3 uses
  silence only to choose among the tied busiest addresses; rule 4 never closes the newcomer. CONFIRMED against code:
  this is today's `Receiver::poll` choice (src/core/replication.cpp:791-801) with a silence preference added inside
  it, and `serve_pending` still runs before `accept` (:783), which the text now requires.
- **Fable's departure from my wording is better than my wording.** I suggested refusing the newcomer when its own
  address is the busiest. Rev 4 instead closes that address's oldest, as today, so a primary's fresh reconnect can
  replace its own stalled earlier attempt. I agree.
- INFERENCE, walking the cases through the new rule: one source (silent or byte-sending) only ever loses its own
  connections, so a reconnect from another address is untouched; many silent sources lose their silent connections
  before a reconnect that has sent its first bytes; many byte-stalling sources, or a reconnect whose first bytes are
  delayed, can still close the reconnect. The last two are recorded UNRESOLVED under AFR-R-21 (5.4, 10.2 item 7),
  which matches what I'd expect and what I measured.
- Section 13's new test (one byte-sending source, Hello at once and delayed 200 ms, plain TCP and TLS, with
  revision 3's rule as the negative mutation) would catch F3 if it came back. CONFIRMED: that shape passes on main
  today (results/p42_byte_src_main8791.txt, 4/4 both ways).

## PA decisions at revision 4

| ID | Recommendation |
|---|---|
| PA-1 to PA-5 | Yes. F1, F2 (as recorded) and F3 are met in the text |
| PA-6 leaf lifetime | 1 year until live reload exists, as Fable recommends |

# Codex HOLD at 5f6dbe3a (2026-12-15 19:21 UTC): Duet agrees, my APPROVE at 5f6dbe3a is changed to HOLD

Codex's review of revision 4 (PR #322 review comment, 19:21:34 UTC) holds on one rollout inconsistency (C2) and two
wording fixes. I checked each against the text at 5f6dbe3a and the code at main 1d4d9feb. All are right, and I
missed the first one in my approval above.

- CONFIRMED: 5.7 (lines 349-351) says that in TLS mode "a channel the current slice does not yet cover is refused:
  the process will not start if it would listen on it", which includes loopback. The same section's closing lines
  (365-366) say "In S1, a TLS-mode `snc_server` therefore runs only where its admin and client ports stay on
  loopback", i.e. those uncovered listeners stay open on loopback. The two contradict.
- CONFIRMED: `snc_server` always constructs the client listener (`net::NetServer server(...)`,
  tools/snc_server.cpp:1073) and makes admin optional (`if (admin_port != 0)`, :1395). So under the refusal rule as
  written, a TLS-mode `snc_server` could not start in S1 or S2 at all, and the S1 tests in section 13 would have no
  stated way to start one.
- CONFIRMED: 5.3 line 182, "No per-member name check is made on replication or Paxos", is true only of the
  accepting side; the dialing side now checks the expected name. Section 12 line 492 still says S1 closes
  "H1 for silent connections" without the prompt-first-byte qualifier that 5.4 and 10 now carry.
- CONFIRMED: merging pr322 into main 1d4d9feb conflicts in docs/handoff/REVIEW_QUEUE.md only (local trial merge).

**Verdict at 5f6dbe3a: HOLD**, for Codex's three items. My suggestion matches Codex's: in TLS mode, disable
uncovered listeners and dials entirely (client listener until S3, admin and witness until S2), give each slice a
positive startup case, and leave "mixed loopback" out unless cody chooses it. The rest of my revision 4 review (F3
fixed, eviction rule, tests) stands.

# Re-review at revision 5, head 02e36261 (2026-12-15)

Commits since 5f6dbe3a: 1d4d9feb (main merged), 83156221 (design rev 5, Codex's HOLD at 5f6dbe3a), 02e36261 (queue).
Also adds docs/handoff/PR322_Codex_Review.md and PR323_Codex_Review.md (Codex reviews filed verbatim).

**Verdict: APPROVE at 02e36261** (design text only; implementation, OpenSSL and each slice still need cody's yes).

- **C2 contradiction fixed.** 5.7 now says an uncovered channel is disabled outright in TLS mode, loopback
  included; `snc_server` in TLS mode before S3 does not construct the client listener, and `--port`, `--admin-port`,
  `--peer-admin` refuse start. The old "S1 runs with loopback admin and client ports" sentence is gone. I grepped
  rev 5 for the old wording ("optional on loopback", "stay on loopback", "S2 control", "H1 for silent"): no hits.
- **Witness channels moved into S1, with a reason I checked.** CONFIRMED: the snc_server header (tools/snc_server.cpp
  about lines 94-98) says a replicated node without `--control` needs `--witness` or `--leases` for mint leases, and
  `--lease-authority` is required on a replicated node. So rev 4's S1 (no witness) could not have started a TLS pair;
  rev 5's S1 can.
- **Startup profile per slice** (5.7) and positive plus negative startup tests (13) are present for S1, S2, S3. S1's
  data path is exercised in process (test_replication, test_cluster, test_afr_r33 over real TCP), which is the only
  way without a client port. INFERENCE: reasonable; those tests drive the same Sender/Receiver/seed/node-link code.
- **Wording fixes done:** 5.3 now limits "no per-member name check" to the accepting side; 12 limits the H1 claim
  to the many-source prompt-first-byte case pending S1's test.
- Not changed and still as I approved at rev 4: the eviction rule (F3), the dialer checks (F1), H1 cases recorded
  UNRESOLVED.

## PA decisions at revision 5

| ID | Recommendation |
|---|---|
| PA-1, PA-2, PA-4, PA-5 | Yes |
| PA-3 (now: plaintext mode loopback only; TLS mode all TLS, uncovered channels disabled) | Yes |
| PA-6 leaf lifetime | 1 year until live reload exists |

## Owner decision on PA-1 to PA-6 (recorded 2026-12-15)

cody, 2026-12-15 21:56:51 UTC, answering whether he approves PA-1 to PA-6 on #322 at 02e36261 (rev 5):
"Yes, on just like Codex says, with 1 year on the certs."

Duet's reading: yes to PA-1 through PA-5 as recommended, and PA-6 at a 1-year default leaf lifetime, for the design
at 02e36261. This approves the design decisions only; per the design itself, implementation of each slice (and the
OpenSSL dependency at S1) still comes as its own PR and review. For Fable to file on main.
