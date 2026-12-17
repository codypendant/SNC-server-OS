# TLS session resumption for one-shot dials: design proposal (PROPOSED)

Status: PROPOSED, for Codex and Duet to rule on before any of it is kept (cody, 2026-12-17 05:43 UTC: "We'll
put something in the repo so the other two can decide on this design as well"). It would revise
`PORT_AUTHENTICATION_DESIGN.md` 5 ("No session tickets in the first slices"), 9 (cost) and 11 (session
resumption out of scope). The experiment's
code is `TLS_RESUMPTION_EXPERIMENT.patch` (against `src/net/tls.cpp` at `c0de4bc`); it is not on the branch.

## 1. Problem (FACT, dev VM, 4 vCPU)

- Every HA, admin, witness and move request is one TCP connection (`ha::ask`, design `CONTROL_CONNECTIONS_DESIGN.md`;
  KEEP is off in TLS mode). In TLS mode each pays a full mutual handshake.
- One-shot ask to an idle witness, 300 sequential (`ha::ask "HEALTH"`, member certificate): plain 0.12 ms p50;
  TLS 2.4 ms p50 after the pickup fix in `c0de4bc` (5.7 ms before). CPU per ask: about 1.1 ms in the dialer and
  1.3 ms in the witness. Callgrind on the dialer: ECDSA verify (server certificate and CertificateVerify) about 35%;
  the X25519MLKEM768 key share (X25519 and ML-KEM-768 keygen) is the next large part.
- A slot move's copy ahead does a linearizable placement read per `STAGE` (node to witness, then two Paxos
  rounds to all witnesses), so each 4-object request pays at least three handshakes in sequence.
  `test_s1` health (10,000 objects, 4 per request, driver deadline 60 s), copy-ahead time from the driver log:

| Build | Copy ahead | Result |
|---|---|---|
| plain | 20.1 s | pass |
| TLS, `c0de4bc` | 60.3 s, 60.9 s | fail (STUCK deadline) |
| TLS + this proposal | 46.9 s, 48.4 s, 51.3 s | pass |

  With resumption the one-shot ask is 1.5 ms p50 (dialer CPU about 0.7 ms, witness about 1.0 ms).

## 2. Proposed rules

1. Servers issue one TLS 1.3 stateless ticket per handshake under a key the process draws at start
   (OpenSSL's default); a restart, and so any certificate or CA change (certificates load only at start),
   invalidates every ticket it issued.
2. A dialer keeps at most one ticket per (ALPN channel, expected name, IP:port), in memory, at most 1,024, and
   uses each ticket once (TLS 1.3 single-use recommendation). A ticket from channel A is never offered on B.
3. Resumption is `psk_dhe_ke` only (no `SSL_OP_ALLOW_NO_DHE_KEX`): every connection still runs the (EC)DHE
   exchange, so forward secrecy holds. No early data (`max_early_data` 0), so no replay surface.
4. Ticket lifetime 300 s (`SSL_CTX_set_timeout`), checked by both sides.
5. A resumed handshake runs no verify callback, so both sides re-run the full-handshake identity check on the
   certificate the session carries: one URI name, this cluster, role allowed on this port (server side), member
   with the expected name and the expected ALPN (dialer side), and not expired or not yet valid. Any failure
   closes the connection as a refused handshake.
6. `tls::close` marks the connection shut down before freeing it (no bytes sent); without that OpenSSL makes
   the connection's ticket unusable. TLS 1.3 no longer ties resumption to a clean close (RFC 8446 6.1).
7. A session id context is set (OpenSSL refuses resumption with client certificates without one).

## 3. What it does not do, and open questions for the reviewers

- Margin: 47-51 s of a 60 s deadline is not much on this VM; two suites in parallel would likely fail it. What
  remains is mostly the hybrid key exchange and the witness's thread per connection. Changing the key-exchange
  groups is a security decision and is not proposed.
- Revocation: there is none in the design (rotation is by CA and restart, 5.5); resumption keeps that. A
  certificate that is still valid but should no longer be trusted keeps working for up to 300 s through a
  ticket only if the server process that issued it is still running with the same CA, which is already true of
  its open connections.
- The chain is not re-verified on resumption: the ticket is encrypted under this process's own key from a
  handshake verified against this process's only CA store. Go re-verifies the chain on the server side
  (below); we could too, at the cost of one ECDSA verify per resumption.
- Flood interaction: a resumed handshake is cheaper for both sides; acceptor pools and per-source caps are
  unchanged. A flooder cannot resume without a ticket's secret.

## 4. Alternatives

- **Kept connections in TLS mode** (K0 KEEP, off by design in TLS): removes the handshake from steady-state
  asks altogether; bigger change (identity per kept connection, admin port design 4.3), separate slice and
  decision.
- **Fewer control reads per move**: one linearizable placement read per `STAGE` is the migration safety
  argument (`MIGRATION_FAIL_CLOSED.md`); not proposed.
- **Accept the cost**: leave `test_s1` health failing in TLS mode as a recorded limit; not recommended.

## 5. Prior art

- Go `crypto/tls`: the server re-verifies a client certificate chain (validity period, roots) on resumption and
  calls `VerifyPeerCertificate`/`VerifyConnection` again; the client checks only expiry
  (https://golang.org/issue/31641; https://groups.google.com/g/golang-codereviews/c/sAU6rjUXupU). etcd and
  CockroachDB use Go's TLS and inherit that behaviour (https://etcd.io/docs/v3.6/op-guide/security;
  https://docs.cockroachlabs.com/docs/v24.1/security-reference/transport-layer-security.md).
- OpenSSL: TLS 1.3 tickets arrive after the handshake, so a client stores them through the new-session
  callback (https://docs.openssl.org/3.0/man3/SSL_CTX_sess_set_get_cb); the verify callback does not run on a
  resumed session (seen in the experiment), so the identity check has to read the stored peer certificate.
- TLS 1.3 (RFC 8446, revised as RFC 9846): a PSK from a ticket replaces the certificate in the resumed
  handshake; with (EC)DHE it keeps forward secrecy (https://www.rfc-editor.org/rfc/rfc9846.html 2.2).

## 6. The real choice: resumption or kept connections

### 6.1 Where a copy-ahead STAGE spends its time

Each copy-ahead request (4 objects) is one `MOVE STAGE` from the driver to the destination's admin port. The
destination's handler checks the move with `PLACEMENT SYNC` to one witness (`migrate.h` `current()`), and that
witness runs `read_linear` (`paxos.h`): a READ round and a PREPARE round, each a one-shot ask to all three
witnesses, itself included, run in parallel and joined. So each STAGE makes 8 dials in 4 sequential levels:

| Level | Dials | Plain | TLS | TLS + resumption |
|---|---|---|---|---|
| driver to destination (`MOVE STAGE`) | 1 | about 0.12 | about 2.5 | about 1.6 |
| destination to witness (`PLACEMENT SYNC`) | 1 | 0.12 | 2.51 | 1.58 |
| witness READ round | 3 | +0.36 | +3.46 | +2.32 |
| witness PREPARE round (one synced promise per acceptor) | 3 | +1.67 | +4.73 | +3.36 |
| `PLACEMENT SYNC` total | 7 | 2.15 | 10.7 | 7.3 |
| whole STAGE in `test_s1` health (copy time / 2,500) | 8 | 8.0 | 24.2 | 19.6 |

Milliseconds, p50 of 600 one-shot asks against three idle witnesses on the dev VM (4 vCPU), measured at
`232e497`. The witness rows are measured. The driver row is assumed equal to the destination row, because it is
the same one-shot dial to a different server. The last row comes from section 1. The witnesses' CPU for the same
1,800 asks was 2.5 s plain, 18.1 s TLS, and 12.3 s with resumption.

Under the test's load, each STAGE costs more than the sum of its idle levels. The extra over plain is 16.2 ms in
TLS against 10.9 ms idle (a factor of 1.49), and 11.6 ms with resumption against 6.6 ms idle (1.77). INFERRED:
the dialing and handshaking share the 4 vCPUs with the shards and the writer. The estimates below scale the idle
saving of each level by these factors.

Plain mode needs 20.1 s for the same copy. 2.15 of its 8.0 ms per STAGE is the placement read, and 1.67 ms of that
is the PREPARE round's synced promise. No connection change removes that promise. The rest of a plain STAGE is
the destination's staging and durable write.

### 6.2 Options (copy-ahead time out of 60 s)

| Option | Removes | Estimate | Basis |
|---|---|---|---|
| none (TLS today) | nothing | 60.3-60.9 s | measured, fails |
| resumption only (section 2) | about 40% of each handshake's cost | 46.9-51.3 s | measured |
| K-node only: SYNC from the MOVE handler on a kept connection | 1 of 8 dials | about 51 s | INFERRED |
| resumption + K-node | as both | about 42 s | INFERRED |
| K-drv + K-node: also the driver's MOVE steps kept | 2 of 8 | about 43 s | INFERRED |
| K-both: K-node + the witness READ and PREPARE rounds kept | 7 of 8 | about 29 s | INFERRED |
| K-all: K-both + K-drv | 8 of 8 | about 20-21 s (plain) | INFERRED |

K-node alone barely helps, because 6 of the 8 dials are the witness's own rounds, and 2 of those are dials to
itself. A kept connection is assumed to cost what a plain request costs. Its symmetric crypto is not measured,
and it is small next to a handshake.

### 6.3 What each option changes in accepted design text

- **Resumption:** `PORT_AUTHENTICATION_DESIGN.md` section 5 ("No session tickets in the first slices") and the
  out-of-scope list in section 11.
- **K-drv:** the driver's MOVE steps are already on the closed list of #130
  (`CONTROL_CONNECTIONS_DESIGN.md` 4.2). But kept connections are off in TLS mode on both sides
  (`PORT_AUTHENTICATION_DESIGN.md` 18). The change turns them on in TLS mode for listed callers.
- **K-node:** adds a caller to the closed list: the MOVE handler's `PLACEMENT SYNC`. The SYNC of the start
  barrier and of a promotion stay one-shot (4.2, 4.5). The witness's `serve()` keep handling (4.4) is designed
  but not built; K1 has not started.
- **K-both:** contradicts two statements in #130: "Every READ inside `propose` and `read_linear` ... stays
  one-shot" (4.2), and section 6, where Paxos writes stay one-shot unless their own proposal says otherwise.
  PREPARE writes a promise. To keep the HA path one-shot, as 4.5 decided, the witness keeps its rounds only for
  a SYNC whose request is marked as coming from a MOVE handler. A start-barrier or promotion SYNC, and every
  `ha/<g>` machine, stays one-shot.
- **All K options** need the K1 library and pool, and both servers' keep handling with TLS.

### 6.4 Failure modes each adds

- **Resumption:** see sections 2 and 3: a stale identity is re-checked on every resumption, rotation means a
  restart, and tickets are keyed per channel.
- **K, stale connection after a failover or witness restart:** the peer's socket is gone, so the next request
  fails at once or at its deadline. For READ and SYNC that is a lost read, retried one-shot (#130 4.7). For a
  PREPARE it is a missing promise, and `read_linear` already retries with a new ballot. Deadlines per request
  are unchanged, so failure detection is unchanged.
- **K, certificate rotation and expiry:** rotation is a restart, which closes the kept connections with it. A
  peer certificate that expires while a connection stays open keeps working until the connection closes. The
  design already records this for every open connection (`PORT_AUTHENTICATION_DESIGN.md` 5.4, 10.2 item 3a).
  Kept connections make that window as long as the connection lives. Proposed: check the stored peer
  certificate's expiry at each checkout, or cap a kept connection's age below the expiry warning.
- **K, fencing on a kept link:** fencing rests on ballots, terms and epochs in the payloads, not on the
  connection (#130 4.5). One request at a time with an echoed sequence number means a late reply is never
  taken for a new one. A connection is closed on any timeout or mismatch.
- **K, under a flood:** kept connections skip the acceptor's handshake slots, so placement reads keep working
  while strangers flood. Re-dialing a broken one competes for the known-address pool of 4, as a one-shot dial
  does today.
- **K, descriptors:** bounded by #130's idle caps (4.3, 4.4). Each witness holds about two per peer, plus one
  per node that moves slots.

### 6.5 Recommendation

**K-all on the slot-move placement-read path, not resumption.** That means four things:
- the driver's MOVE steps kept in TLS mode;
- the MOVE handler's SYNC on a kept connection;
- the witness's READ and PREPARE rounds kept for that SYNC only;
- everything on the HA path staying one-shot.

The reasons:
- It removes the cause rather than discounting it: 8 handshakes per STAGE become 0.
- It is the only option estimated to bring TLS back to plain (about 20 s). Resumption leaves 9-13 s of headroom,
  and K-node gives about the same.
- Its failure modes are the ones #130 already reasons about.

What it costs:
- It is the larger build: the K1 pool, keep handling in the witness's `serve()`, and kept TLS connections.
- It changes #130's closed list and two of its one-shot statements, and the port-auth rule that keeps
  connections off in TLS mode. Those changes go to cody after Codex and Duet rule.

**Until then:**
- Resumption stays unapplied.
- The test deadline and the linearizable read are unchanged.
- `test_s1` health stays a known TLS-mode failure in CI, recorded rather than skipped. It is the reviewers' call
  whether that blocks S3.
- Even with K-all, plain mode's 20 s is the floor: the synced promise and the staging remain.

## 7. Asked of Codex and Duet

Break it: stale identity after rotation or expiry, ticket reuse across roles, ALPN channels or addresses, a
ticket offered to a different process at the same address, interaction with the acceptor slots under a flood,
and whether the margin in section 1 is enough to keep it at all. Then rule on section 6: the per-level numbers,
the estimates and their load factor, the design-text changes, the failure modes of kept connections (above all
a kept PREPARE, and expiry on a long-lived connection), and the recommendation.
