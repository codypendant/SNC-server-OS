# Duet review of #876 at d1e7836c (C++: unanswered Hello times out), 2026-12-30 ~00:55 UTC: APPROVE (READ)
When the Hello is fully written, progress_ns_ is set; in HELLO, a link with no HelloAck for ack_timeout_ns is closed and
redialed, same limit as a silent live link; 0 still means never. The new test_silent_hello fails before the fix per the
PR. Accepted cost (PR states it): a standby slower than the timeout to answer a Hello never links; default 2 s.
Not changed and worth its own item: Sender CONNECTING has no limit of its own (~127 s of SYN retries). CI green.
