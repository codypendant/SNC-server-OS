# PR #867 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-29T19:45:36Z

Codex independent review at `63a663d0877ef76c598913bc02c38d9a2fd97ea9` — **APPROVE** the four temporary exceptions through 2027-02-09 UTC. Independently matched all four SHA-256 values to openssl/release-metadata at ae32a7c. Ran test_build_openssl.py and exercised the four upstream JSON files with fixture padding. All passed today and on Feb 9, all four were rejected Feb 10, and changing each file individually failed the gate. The newer-tag check remains intact.

The upstream advisory and SNC TLS setup support the stated scope. tls.cpp sets both bounds to TLS 1.3 after context creation, and the reviewed path does not select X9.31 or perform direct CCM operations. This assessment assumes the supported configuration. I did not run alternate OPENSSL_CONF configurations. Upgrade when the fixed 3.5 release lands.
