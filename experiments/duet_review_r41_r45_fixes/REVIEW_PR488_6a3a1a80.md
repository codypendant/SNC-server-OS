# Duet review: PR #488 (refound slice 1: snc_ctl witness-state / refound-state) at 6a3a1a80
Baseline: main 5affcff9 (#485 merged). Head moved during review: first read b59649f7, final 6a3a1a80
(confirmed via the API before reporting). Codex posted HOLD at b59649f7; Fable's reply says both fixed at 6a3a1a80.

## What I checked (CONFIRMED unless labelled)
- Scope: snc_ctl gains two offline verbs; paxos.h makes `Acceptor` and two offline helpers public; one test file;
  CMake links OpenSSL::Crypto into snc_ctl. No change to the running witness or server.
- IN is never written: `Node::init` with no peers only calls `load()`, which only reads. OUT is written with the
  witness's own exclusive save (tmp, fsync, link, fsync dir), refusing an existing OUT twice (stat, then O_EXCL/link).
- Refusals match design 4.1 and T8: ID not B, B neither L nor 0, L 0, NEW 0 or L, F below 2^32, F below the accepted
  next, V not above chosen/open/accepted, no room for one 2^32 take, and (new) V >= 2^63.
- Historical body layouts: the witness has written only "next N by TAG" (b2c72d9d onward) and "next N id X by TAG"
  (cb7072b1 / f7a8d4cb onward). The strict parser at 6a3a1a80 accepts exactly those two and the empty body.
- Procedure (4.4 step 4-5): one run, one output installed everywhere, so `--new random` is drawn once. Fine.
- Tests: test_refound_state.py at 6a3a1a80, 9 of 9 scenarios pass locally (RelWithDebInfo).

## Probes at b59649f7 (both now fixed; Codex reported the same two first)
- `--version 18446744073709551615` was accepted and wrote `open leases 0`; the read-back check passed because
  v+1 wrapped too. At 6a3a1a80 refused ("below 2^63"); the nearlimit scenario covers 2^63-1.
- A damaged body "next 99 garbage" was read as a pre-identity value (ID 0, next 99) and refounded with --from 0.
  At 6a3a1a80 refused as damaged evidence.

## Mutants (test_refound_state.py as oracle)
- b59649f7: 14 of 16 caught. Survivors: dropping `acc_value.version` from the V bound (INFERRED equivalent: the
  accepted value is at the open instance, which is already in the bound) and dropping the post-write read-back
  check (defence in depth; nothing else should differ).
- 6a3a1a80: re-ran the key ones (accepted floor, V <= top, ID != B, open = V+1) plus five on the new code:
  2^63 bound caught, next <= limit caught, 6-token/16-hex shape caught. Two survive:
  - dropping the `t[size-2] == "by"` check: no test has a right-sized body with a wrong keyword
    ("next N id X foo T", "next N foo T").
  - loosening the 4-token form to any size >= 2: no 5-token body ("next N x by T") is tested.
  Test gap only, not blocking: the parser code is right as written.

## Limits
- CI at 6a3a1a80 was still running (fast tests, TLS process tests) when I reported.
- Codex's re-review of 6a3a1a80 not seen yet.

**Verdict at 6a3a1a80: APPROVE** (note: two body-shape test gaps above).
