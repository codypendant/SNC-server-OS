Probes for PR 572, added temporarily to tests/test_afr_r33.cpp at 89e2f83e (not committed to the PR), run under DUET_PROBE=1.

duet_pass2_partial: two streams. Stream 0 has a lost rename (a valid spare). Stream 1's spare is a byte copy of its
newest segment. Result: exit 134 "adopt WAL spare failed"; stream 0's spare was already renamed to its segment.

duet_zero2: rolled_dir("dz", 6000). The newest segment is renamed to spare.tmp, then its first N blocks are zeroed.
  N=1 (header only): refused, "records but no valid header".
  N=2 or 3 (header and first data block): start exits 0; the next restart counts 5865 of 6000 accounts.
