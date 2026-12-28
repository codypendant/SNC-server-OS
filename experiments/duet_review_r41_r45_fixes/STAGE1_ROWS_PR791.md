# #791 and "closing" Rust Stage 1: what the behaviour list says (READ, 2026-12-28 03:10 UTC)

rust/parity/behaviors.tsv at 6321aed1, rows with stage 1: rust=yes 66, partial 49, no 183. #791 changes no row; the seven rows its
body says it completes (conn_set soft/hard limits, answers after close, kOutHard, refused_ring, wal_buffer_cap_bytes,
waiters lsn-order) still read "no" in the file. Not checked: how many "no" rows are built but not yet marked.
