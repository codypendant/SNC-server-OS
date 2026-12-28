# Duet review: PR #780 (Rust witness follow-up) at 51bc65fd

- Head at start and end: 51bc65fdb22a43e442b07d4f9186c7f0a0fcf839 (83e2c84e + merge of main 4d314411; merge tree equals the
  clean merge, checked).
- Codex: no "Codex independent review" comment on #780.
- Verdict: APPROVE 51bc65fd. Note: it now CONFLICTS with main 6a3e4203 (#747) in rust/src/sys.rs; needs a merge before merging.

## Ran (C++ snc_witness and Rust snc_rs_witness built at 51bc65fd; probes/probe780.py, output probes/780_probe.txt)
Requests, one witness of each, same sequence:
- SAME: PLACEMENT CAS 000000000000000000001 (21 digits) -> OK; CAS with 31-digit padded 2 -> OK; CAS 2^64 -> NO bad request;
  CAS 23 real digits -> NO bad request; CAS 2^64-1 -> NO version 3; CAS 22 zeros -> NO bad request.
- SAME: PREPARE with 21-digit padded version and 22-digit padded ballot -> PROMISE; ACCEPT with 23-digit padded ballot -> ACCEPTED;
  PREPARE padded 28-digit ballot -> PROMISE; ACCEPT/PREPARE ballot 2^64 or 23 real digits -> NO bad request;
  COMMIT padded 22-digit version -> OK; COMMIT 2^64 / 23 digits -> NO bad request; LEASES TAKE 2^64+1 -> NO bad request;
  LEASES TAKE 25-digit padded 1 -> BLOCK 4294967296 4294967297 (ids random); DEBUG SET-COUNTER 27-digit padded -> OK.
- DIFFERENT (already documented in rust/README.md, not new): "-1" and "+3". C++ reads CAS -1 as 2^64-1 (NO version 3), CAS +3
  as 3 (OK); PREPARE ballot -1 makes C++ promise 2^64-1, after which C++ NACKs every ballot (NACK 18446744073709551615) until the
  instance closes. Rust answers NO bad request. Later replies differ only as a consequence. Rust is the stricter one.
State file (start without --new-state):
- SAME, both exit 2 "cannot read line": 21-digit zero-padded open, promised, chosen version, accepted ballot, accepted version;
  21-digit non-zero open, accepted ballot; promised 2^64; chosen version 23 digits.
- SAME, both start: 20-digit zero-padded open; baseline; a chosen body holding a 21-digit padded number.
Rust tests: cargo test --release --test witness (9, all ignored by default) and the trace unit test a_verb_is_cut_as_in_cxx: pass.
Ignored cross-engine set with SNC_CXX_WITNESS, seeds 1, 2, 3: 9/9 pass each (about 38 s). Run on the host loopback, not inside
own_net.sh's namespace (no sudo unshare used).

## Read
- 83e2c84e: Line::number drops the 20-digit cap; Store::decode checks the first word (two for accepted) is at most 20 chars, as
  C++ number(2)/number(3) in tools/paxos.h. Value bodies are not numbers in either engine.
- Finding (low, inferred, not run): lease_state() and ha.rs read numbers inside chosen value bodies (e.g. "next N") with
  Line::number, now uncapped. A damaged body with a >20-digit zero-padded number would be read by Rust; C++ reads such bodies with
  stream/strtoull parsing, which also accepts zero padding, so likely the same. Not probed.

## Not run
- The Python suites in rust-witness.yml (ballots, hardening, lease, readiness, mixed placement); witness_build.sh mixes.
