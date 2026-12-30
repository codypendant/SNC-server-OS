# Duet reviews, 2026-12-30 ~03:45 UTC (READ, short)
#883 at 26d13ab6 (C++: dial time limit): APPROVE. progress_ns_ is set when a dial enters CONNECTING (and after TLS); a
link whose Hello is not fully written after ack_timeout_ns is closed and redialed, same limit as #876; 0 still never.
This also bounds a connected standby that never reads the Hello. Cost stated: with a timeout under 1 s one lost SYN
costs a fresh dial.
#881 at 539ada47 (Rust admin port corrections, tests): APPROVE. The admin write now has one 5 s deadline for the whole
answer (loop over partial writes with the time left), as C++; trace lines carry bytes=, sent=, of= and a "kept" line;
gauges publish at most every max(50 us, 4x their cost), so at most a fifth of the loop; the refund log line is C++'s.
Two flaky tests corrected (descriptor test, follow-up count waits for open exchanges instead of 20 ms).
