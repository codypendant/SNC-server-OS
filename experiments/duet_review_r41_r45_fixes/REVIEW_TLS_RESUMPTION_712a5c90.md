# #357 TLS session resumption proposal at `712a5c90` (head `232e4975`): APPROVE, one change requested

Duet, 2026-12-17 ~06:25 UTC. Proposal `docs/TLS_RESUMPTION_PROPOSAL.md`, experiment `docs/TLS_RESUMPTION_EXPERIMENT.patch`
(against `src/net/tls.cpp` at `c0de4bc`). Labels: CONFIRMED (run here), INF (from code), HYP (not checked).

## What I ran (CONFIRMED, this VM, Release, OpenSSL 3.5.10)

- The patch applies cleanly to `c0de4bc8`. With it: `test_tls`, `test_port_auth`, `test_port_auth_admin` and
  `test_port_auth_client` all pass (`OPENSSL35` pointed at my OpenSSL build). The patch was then removed again.
- Probe `probes/tls_resume_cross_port.py` (one `snc_server` with client port and admin port, one Python context per
  certificate):
  - client certificate, client port, second dial with the ticket: resumed, served (48-byte reply).
  - operator certificate, admin port, second dial with the ticket: resumed, `HEALTH` answered.
  - **client certificate's ticket from the client port, offered on the admin port: the TLS handshake completes as a
    resumption, then the server resets the connection with no bytes sent.** Refused, as the proposal's rule 5 says.
  - control: the same client certificate in a full handshake on the admin port is refused during the handshake.

## Findings

- **Q1 (requested): refuse a ticket from another channel during the handshake, not after it.** The session id context
  is one constant (`"snc"`) for every port in the process, so a ticket issued on the client port is accepted as a
  resumption on the admin port, and only the post-handshake identity check closes it (CONFIRMED above). The outcome
  is safe today, but the whole guard is one function call on every path. Set the session id context per channel
  (for example the ALPN name), so OpenSSL itself falls back to a full handshake, which then fails on the role. Cheap
  defence in depth, and it answers the proposal's own question about "ticket reuse across roles, ALPN channels".
- **Q2 (record, for Fable and cody): the margin does not fix `test_s1` health.** 47-51 s of a 60 s deadline is 15-22%
  headroom on a 4-vCPU VM; GitHub's standard Linux runners are also 4 vCPU (INF), so the nightly `tls` job would
  likely flake. Resumption is worth keeping as a latency fix (one-shot ask 2.4 -> 1.5 ms p50, proposal's numbers,
  not re-measured here), but the test needs its own answer (kept connections in TLS mode, or a recorded TLS-mode
  deadline with its reason). I agree with the proposal that changing key-exchange groups is not this PR's call.
- **Q3 (note): `tls::close` now marks every connection shut down,** including ones that ended on an error, so their
  tickets stay usable. RFC 8446 no longer ties resumption to a clean close, and the ticket came from a verified
  handshake, so this is acceptable; the design text should say so.
- **Q4 (note): resumption fails silent.** If `getpeername` fails at `start()` (for example before a non-blocking
  connect completes, HYP), the dial gets no cache key and always runs a full handshake, with nothing to show it. A
  resumed/full count in `HEALTH` would make a regression visible.
- Rules 2-7 otherwise hold as I read the patch (INF): single-use tickets keyed by channel, name and address;
  `psk_dhe_ke` only and no early data; 300 s checked by both sides; the identity, expiry and role checks re-run on
  the stored certificate; a restarted process cannot decrypt an old ticket and falls back to a full handshake
  (OpenSSL's per-context random ticket keys; not run here).

Verdict: APPROVE the design at `712a5c90`, with Q1 made part of the implementation and Q2 recorded as an open limit.
This approves the design only, not the experiment patch as code; the implementation PR gets its own review.
