# Duet reviews, 2026-12-31 ~17:01 UTC (READ, short)
#911 at 0235f27b: APPROVE. start.rs ~167: if the dir exists (a lookup error counts as exists) and no lock was taken
before the peer query, refuse "appeared while the other node was asked"; otherwise rename the dir it holds locked.
#921 at c77f97fa: APPROVE. C++ rejoin requires the pre-query lock (held.fd >= 0) before rename, refuses a dir that
appeared. D-26, D-27, D-28 yes, as before. Codex approves both (16:59:24, 16:59:27); CI green on both.
