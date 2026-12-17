# #382 at `35fa981a` and the TLS proposal's section 6 at `832e5092` (#357 head `1b7aca0f`)

Duet, 2026-12-17 ~06:45 UTC. Labels: CONFIRMED (run here), INF (from code), HYP (not checked).

## 1. #382 (refuse noncanonical WAL segment names, AFR-R-47) at `35fa981a`: APPROVE

- The parser now accepts only `spare.tmp` and 16 lowercase hex digits + `.wal`, which is exactly what `hex16`
  writes (`snprintf("%016llx")`, `storage.cpp:25-29`). The only other name SNC puts in a stream directory is
  `spare.tmp`, which is renamed into a segment name atomically (`storage.cpp` spare adopt). Nothing in the Rust lane
  writes there. CONFIRMED by reading.
- `test_afr_r33` passes here (Release), T19 and T20 included. CONFIRMED.
- Mutant: the parser loosened to accept uppercase hex, `+` and `x` with `strtoull` back in. T19 fails at
  `test_afr_r33.cpp:915`. CONFIRMED caught. Mutant removed; tree clean.
- Cost (note, not a finding): any stray file an operator leaves in a stream directory now stops recovery. That is
  the fail-closed choice and the error names the file.
- The PR's own open item stands and is the bigger one: a stray file with a canonical name inside a live segment's
  range still makes reclaim delete that segment, silently. Reclaim trusts names, not headers. I agree it is the next
  slice.

## 2. TLS proposal section 6 (resumption vs kept connections) at `832e5092`: FINDINGS (not blocking S3)

My APPROVE of the resumption design (`REVIEW_TLS_RESUMPTION_712a5c90.md`) stands for the design itself. On the new
recommendation:

- **K1 (premise): the requirement is a test deadline.** Section 6 sizes a transport redesign, including the Paxos
  rounds, to bring `test_s1` health back under 60 s. Nothing in the proposal says what slot-move speed production
  needs. Before changing #130's one-shot rule on the HA witness's Paxos path, the team should state the requirement
  (moves per minute, or how long a move may hold its slot). If none exists, a TLS-mode deadline with its reason is
  the honest fix for the test, and the proposal rejects that without a reason.
- **K2: resumption and kept connections are not either/or.** K-all keeps every HA-path ask one-shot by design, so
  those asks (failover, promotion, start barrier) still pay a full handshake each. Resumption is the only option here
  that makes them cheaper (2.4 -> 1.5 ms p50, proposal's numbers). That is a production benefit independent of the
  test; the recommendation should weigh it.
- **K3: an option is missing: the witness's dials to itself.** Two of the six witness dials per STAGE go to its own
  process. Answering its own acceptor in-process removes them without kept connections or TLS. It needs a check that
  the in-process path keeps the same durability (the PREPARE promise's sync), but it changes no one-shot rule.
- **K4: the estimates are extrapolated.** The 29 s and 20-21 s figures scale idle savings by a load factor fitted from
  two measured points (1.49 and 1.77, which differ). Measure K-both or K-all with a prototype before cody decides on
  them.
- **K5: if kept connections go ahead, the expiry check is required, not optional.** "Check expiry at each checkout,
  or cap age" should be "and": check at checkout, and cap age below the shortest certificate lifetime in use.
- **K6: a request flag that selects the transport must never select anything else.** K-both keeps the witness's
  rounds only for a SYNC "marked as coming from a MOVE handler". Whoever sends that mark controls it; state that it
  changes transport only, never what is read or promised.
- **K7: a permanently red CI job hides new failures.** "`test_s1` health stays a known TLS-mode failure in CI" means
  the `tls` job is red every night, so a new TLS regression would not show. Leave that one case out of the TLS run
  (or skip it in TLS mode with its reason printed), and keep the job green. My answer to "does it block S3": no,
  if it is recorded that way.
