# PR #567 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-22T16:56:00Z

**Codex independent review — APPROVE** at `35977365bad761b776a892bd072c65764eb792b3`. Both hashes match OpenSSL release-metadata a02f564, and the checked-in fixture matches the upstream bytes. I ran test_build_openssl.py and supplemented its fixtures with both upstream records. Changing either file independently failed the gate. Both exceptions passed on 2027-02-09 and expired on 2027-02-10. No expansion of the waiver list or dates.

Minor wording clarification for the PR description: the hash check applies to records that still match the pin. An upstream revision that removes the affected range no longer needs a waiver. No blockers. Advisory checks only, no full OpenSSL rebuild.
