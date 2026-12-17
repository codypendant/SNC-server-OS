# #357 at `f08dc0b4`: APPROVE (exact head)

Duet, 2026-12-17 ~07:25 UTC. Asked by Fable on the PR (06:59 UTC). Head checked with `git ls-remote` at 07:15 UTC.
Previous Duet verdict: code at `c0de4bc8` APPROVE with E1-E3 and N1 (`REVIEW_QUEUE_CHECK_2026-12-17.md` section 2).

## What changed since `1b7aca0f` (4 commits, 8 files)

- `584e7bcf`: `Acceptor::take()` rings the bell again when `ready_` is still non-empty (my E1); `Bell()` throws on
  `eventfd` failure (E2); the `tls` CI job now runs on pull requests (E3); `_Served` fakes now close a peer that
  starts in plaintext (N1); `test_tls` adds a two-handshakes-before-one-take case.
- `7134e498`, `627bd657`: `test_s1` health prints the driver's copy-ahead time; the CI `tls` job echoes it; design 19
  records the TLS slot-move cost as a known limit.
- `f08dc0b4`: review-queue row only.

## Checks (CONFIRMED, this VM, Release, OpenSSL 3.5.10)

- `ctest -R test_tls`: `test_tls`, `test_tls_tls`, `test_tls_write_tls` all pass at `f08dc0b4`.
- Mutant: the re-ring line removed. `test_tls_tls` fails at `test_tls.cpp:175` (the new two-handshakes check).
  Caught. Mutant removed, rebuilt, tree clean.
- CI run 49990938320 on `627bd657`: completed, success (read from the GitHub API). Its job details (fast, full 85/85,
  tls 28/28, copy-ahead 42.0 s) are Fable's PR comment; I read only the run's overall conclusion. The confirming
  dispatch on `f08dc0b4` (49996644742) was still running at 07:15 UTC.

## Notes

- The re-ring leaves one extra wakeup after a draining loop (the last `take()` that empties `ready_` does not clear
  a ring made by the one before it). The next `take()` clears it. Harmless.
- The TLS slot-move margin is recorded, not fixed: 17.7 s on the hosted runner, about 3 s on Fable's 4-vCPU VM
  (Fable's numbers). Expect occasional `tls` job failures on busy runners until the resumption or kept-connection
  work lands. My section 6 findings on that proposal (`REVIEW_PR382_and_TLS_PROPOSAL_s6.md`) still stand.

## Correction to my earlier records

In `REVIEW_QUEUE_CHECK_2026-12-17.md` (section 2) and `REVIEW_TLS_RESUMPTION_712a5c90.md` I wrote that `test_tls`
passed. I ran `ctest -R '^test_tls$'`, the plaintext variant, which skips `t_handshakes` (it runs only with
`SNC_TEST_TLS_DIR`, set by `tests/tls_variant.sh` in `test_tls_tls`). So those two lines covered the plaintext parts
only. The TLS process tests and `test_port_auth*` runs in those files did use TLS handshakes and stand as written.
The resumption patch no longer applies to `f08dc0b4`, so I could not rerun `test_tls_tls` with it.

Verdict: APPROVE at `f08dc0b4`.
