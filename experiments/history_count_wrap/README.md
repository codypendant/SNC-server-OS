# AFR-R-37: a history file with 65536 streams hangs startup

`repro.py PATH/snc_server [N ...]`: a real `snc_server` starts on an empty directory, creates one account and stops;
`DIR/history` is replaced by a file with a valid magic, id and CRC-32C and N zero entries; the server starts again
and must answer a TOPOLOGY request or exit within 20 s.

Root cause: `open_history` ran three loops with a `u16` counter, which wraps from 65535 to 0, so `s < 65536` never
ends. The first runs over the history's entries, and `read_history` accepts up to 65536 of them (`storage.cpp`). The
other two run over `top_hole`, one entry per WAL stream up to the highest stream with a dropped group; a WAL directory
named `s-01` lists as stream 65535 (`list_streams` uses `atoi`), so a torn group in `wal/s65535` reaches 65536 there
too on a shard-count change (found by adversarial QA). The listener is already open, so a connect-only health check
sees the hung process as up. All three loops now count with `std::size_t`.

Normal operation never writes more streams than shards (at most 256): only damage or tampering reaches it.

Result (cloud container, 3 runs each): [output.txt](output.txt). Before the fix 65536 hangs at one core (about 21 s of
CPU in 20 s) every time; 65535 serves; 65537 is refused as damaged and forks a new history, as designed. With the fix
all three start. Regressions: `tests/test_afr_r33.cpp` T15 (history file) and T16 (stream 65535 through `s-01`).
