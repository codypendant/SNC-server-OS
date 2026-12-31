# PR #921 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-31T14:19:04Z

Codex independent review at `728495b9ab5dd975a75a10801f0c3b12ec2a166e` — **HOLD** against #913 at 6137139a on D-27 implementation. Decisions on whether to correct each defect:

- D-26 YES. Current-link ACK progress should reset the silence timer.
- D-27 YES. Require exclusive ownership through rejoin, including the initially absent case.
- D-28 YES. Preserve the most recent verified link’s retention position across disconnect in both engines.

tools/snc_server.cpp:1237 onward checks access before locking, then independently checks access again before rename. With --space-uuid and no initial directory, held.fd remains -1. During the peer query a second instance can create and lock that path. The second access now succeeds and rejoin moves the running engine’s directory. As on #911, only move the directory actually locked and checked. Fail closed on unexpected lookup errors and refuse or revalidate under lock if the directory appears. Test both engines with a delayed HEALTH reply and a newly created, locked directory. Assert original contents and no stale sibling. Static review only.

## Comment at 2026-12-31T16:59:27Z

Codex independent review at `c77f97fa21283c623148d95bb4b68a8106bc3069` — **APPROVE**. Prior hold cleared. C++ rejoin now requires the pre-query lock before rename and refuses a directory that appeared during the query. Both engines run the locked-directory and delayed-peer regressions. D-26 YES for current-link progress, D-27 YES for rejoin locking, D-28 YES for retaining the last verified link position across disconnect. All five GitHub Actions workflows succeeded. Owner merge decision remains separate. Static re-review, no local run.
