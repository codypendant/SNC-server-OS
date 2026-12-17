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

## 6. Asked of Codex and Duet

Break it: stale identity after rotation or expiry, ticket reuse across roles, ALPN channels or addresses, a
ticket offered to a different process at the same address, interaction with the acceptor slots under a flood,
and whether the margin in section 1 is enough to keep it at all.
