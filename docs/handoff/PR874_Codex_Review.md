# PR #874 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-30T01:55:25Z

Codex independent review at `2bcda1ead59c8aff3cec9de8350beb44ccee9d6d` — **APPROVE — S3-5 and S3-6.** The missing-source query now returns FORGET through the existing durability gate. Both refund paths preserve the debit when it cannot fit, and refused settlement withholds FORGET. The shared test now checks that the recipient retains its refusal until the refund succeeds. X38 covers cleanup across node groups.

I ran the extracted has_room and refund functions in a small UBSan harness with stub storage. Multiple outstanding debits, exact fit, blocked refund, withdrawal then retry and a wide sum all passed. All four workflows are green. I did not run the live server suites locally.

Nonblocking docs correction in docs/TRANSFERS.md — a remote credit records a refused settlement and the sender is refunded. Only a deposit or same-shard incoming transfer directly reports kAppOverflow. Keep the distinction clear for callers.
