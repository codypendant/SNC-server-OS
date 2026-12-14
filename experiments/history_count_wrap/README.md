# AFR-R-37: a history file with 65536 streams hangs startup

`repro.py PATH/snc_server [N ...]`: a real `snc_server` starts on an empty directory, creates one account and stops;
`DIR/history` is replaced by a file with a valid magic, id and CRC-32C and N zero entries; the server starts again
and must answer a TOPOLOGY request or exit within 20 s.

Root cause: `read_history` accepts up to 65536 entries (`storage.cpp`), and `open_history`'s first loop counted them
with a `u16`, which wraps from 65535 to 0, so `s < 65536` never ends. The listener is already open, so a connect-only
health check sees the hung process as up. The other two `u16` loops there run over `top_hole`, whose size is bounded
by the WAL stream directories (`sNNN`, at most 1000), so only the first loop is reachable.

Normal operation never writes more streams than shards (at most 256): only damage or tampering reaches it.

Result (cloud container, 3 runs each): [output.txt](output.txt). Before the fix 65536 hangs at one core (about 21 s of
CPU in 20 s) every time; 65535 serves; 65537 is refused as damaged and forks a new history, as designed. With the fix
all three start. Regression: `tests/test_afr_r33.cpp` T15.
