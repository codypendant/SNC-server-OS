# AFR-R-33: torn atomic group

Disposition: `docs/AFR_R33_DISPOSITION.md`.

- `repro.cpp` / `output.txt`: storage level (PR #257). Recovery drops the group, but `read_stream_range` still delivers its
  first record.
- `standby_divergence.py` / `standby_output.txt`: end to end, with real `snc_server` primary and standby processes, four
  variants. Run `python3 experiments/afr_r33_torn_group/standby_divergence.py build [alone|later|sync|heal]`. It prints
  facts and exits 0 whatever it finds. Account c is a bystander whose deposit puts the transfer's closing record on a
  sector boundary, so totals count a and b only.
- `standby_output_case3.txt`: variant `reconnect` (Codex finding R33-A, case 3). The standby reconnects already holding the
  primary's final LSN with an equal CRC, while the primary's history has a discarded group just below it, and it is accepted
  silently. Run it with the `reconnect` argument; the default run (the four original variants) is unchanged.
