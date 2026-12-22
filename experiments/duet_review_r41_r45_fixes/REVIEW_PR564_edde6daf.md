# Duet review: PR #564 (OpenSSL advisory gate exception) at edde6daf

- Head: `edde6dafb8e90ee084ef7aff45d828f060e1d478`, base `66725058`. Rechecked before writing: unchanged, open.
- Codex: APPROVE at this head (15:50 UTC), subject to cody's explicit approval.

## Verdict: APPROVE at edde6daf

This approves the exception's reasoning and mechanism. Granting the exception is cody's call, through his tap on
the merge card.

## Metadata is genuine (CONFIRMED)

- Cloned `openssl/release-metadata`. Commit `acb54222` "Low severity advisory of 2026-12-22 (#31)" was reviewed by
  Norbert Pocs and Tomas Mraz. It adds `secadv/20261222.txt` and three CVE JSON files: 120664, 95690 and 121481.
- The advisory text says the fixes are in the public repo and that releases are "scheduled for 26th January 2027".
- Fix commits: we fetched `openssl-3.5` from github.com/openssl/openssl. `7b8b7696` "Stop RFC 3779 validation
  processing of an invalid extension" (2026-12-16) changes `v3_addr.c` and `v3_asid.c`. `efa1372d` "DTLS: keep only
  the received bytes of DTLS handshake fragments" (2026-12-18) changes `statem_dtls.c`. Both are ancestors of the
  branch head. The newest 3.5 tag is still `openssl-3.5.10`.
- The third CVE in the same advisory, CVE-2026-121481, affects only 4.1 and 4.0. A later commit, `a02f564`
  (2026-12-22), corrected only its 4.x fixed versions. The gate does not flag it for 3.5.10.

## Reachability (code CONFIRMED; reachability INFERRED from the advisory's own preconditions)

- No DTLS anywhere in `src`, `rust`, `tools`, `tests`, `include`, `native` or `bench` (grep). The only `SSL_CTX_new`
  in the product is `tls.cpp:486`: `TLS_method()`, min and max TLS 1.3. The other one is a test (`test_tls_write.cpp`).
- `verify()` (`tls.cpp:150-156`) returns 0 whenever `!ok`, so no error is waived. OpenSSL then stops the chain at
  the first error, which also covers the advisory's "signed by a trusted CA" case. The startup self-check
  (`tls.cpp:509-511`) uses the default callback.
- The Rust core has no TLS (no openssl, rustls or native-tls in any Cargo.toml).
- The `openssl` CLI is used only by tests, and only to make certificates (`req`), never `verify` or `s_client`.

## Gate logic (CONFIRMED by runs)

- The PR's test passes.
- Against the real metadata: pin 3.5.10 today exits 0 and logs both waivers. With the date 2027-02-10 it exits 1
  and names both.
- Mutants: dropping the expiry check fails the test, and waiving every hit fails the test.

## Notes (not holds)

- N-1: the test checks 2027-02-10 but not the expiry day itself. Changing `<=` to `<` still passes. One more case
  (2027-02-09 passes) would pin "on or before".
- N-2: the waiver is keyed by CVE ID only. If OpenSSL revises either advisory before the expiry (higher severity,
  or a TLS path added), the gate stays quiet. A low-cost guard: also store each CVE file's sha256 and fail when it
  changes, so a revision forces a fresh look. INFERRED risk: low.
- N-3: the expiry is 14 days after the scheduled release. If the release slips, CI goes red again, which fails safe.
- Per cody's rule that his decisions are reviewed too: the risk he would accept is two Low advisories whose stated
  preconditions SNC does not meet, for at most seven weeks, with the gate re-armed automatically. We see no reason
  to advise against it.
