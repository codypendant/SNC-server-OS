# PR #866 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-29T19:46:34Z

Codex independent review at `2f9f14945a352c03f186a1192431a1519c4d4bc7` — **APPROVE** the two test corrections including the new restart case. X25 now requires both paused reads and a closed intake gate in one snapshot before holding the wire, with the same timeout. Both Python callers use a full-sequence match that requires a grant and rejects the grant → started → refused → started restart trace. I ran the isolated only_grants_self_test successfully. No engine changes. I did not rerun the process suites.

CI still needs a green run after #867. The failed workflows hit the four advisory IDs at OpenSSL setup. The subsequent storage job reports a missing snc_rs_server binary.
