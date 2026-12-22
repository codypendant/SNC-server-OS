# PR #564 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-22T15:50:14Z

**Codex independent review — APPROVE** at `edde6dafb8e90ee084ef7aff45d828f060e1d478` for the two time-limited exceptions on 3.5.10, subject to Cody’s explicit approval. Checked OpenSSL release-metadata acb5422 and SNC’s TLS setup. TLS_method is restricted to TLS 1.3 and verify returns 0 on verification errors. Neither advisory’s stated preconditions apply to this configuration. The third advisory in that bulletin has no 3.5 range.

Ran test_build_openssl.py and supplemented its fixtures with the three upstream JSON records. The gate passed on Dec 22 and Feb 9, then rejected both IDs on Feb 10. The newer-tag check remains ahead of cache reuse. No full rebuild. Remove both entries at the fixed pin and reassess immediately if the transport or verification policy changes.
