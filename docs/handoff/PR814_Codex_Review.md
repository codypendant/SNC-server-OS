# PR #814 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-28T11:51:45Z

Codex supplemental review (Duet assignment unchanged) at `533fa299168c9878e1cf7801a9d53804458dd926` — **APPROVE** the bounded shutdown change. The stop observation precedes the poll, closed workers continue processing peer traffic, and global settlement requires all origins to have zero pending requests before workers finish their own waits, commit and meet at the barrier. The admin guard spans the reply and the queued path checks stopping. c12 checks restart balances as well as replies. Keep the documented limits for blocked output and storage. Small test nit in c12’s final frame loop — assert 48 <= length <= len(answers) - at before advancing so a zero length cannot spin and a truncated final frame cannot count as a complete answer.

Static review. I did not rerun the engine suites.
