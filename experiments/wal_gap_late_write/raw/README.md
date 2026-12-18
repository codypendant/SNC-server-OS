# Raw outputs (AFR-R-49 evidence)
Every batch ran in one cloud container: kernel 6.18.44-fc-v2771, ext4 on /dev/vda
(rw,relatime,discard,nobarrier; full line in raw-noload.txt). Load, where noted, came from
`while :; do dd if=/dev/zero of=/var/tmp/snc-ddload bs=4M count=64 oflag=direct conv=fsync; done`
running in parallel. DIR is a fresh `mktemp -d` per batch.

| File | Load | Command |
|---|---|---|
| raw-noload.txt | none | `run.sh BUILD 100` (late modes 0 1, reuse modes 6 2 1 3 4 0 5, late_wal_state) |
| raw-ddload.txt | dd | `run.sh BUILD 100`, as above |
| raw-flock-barrier.txt | dd | `for m in 0 2 0 2; do late_write_after_reap DIR $m 100; done` |
| raw-ring-registered-lock.txt | dd | `for m in 0 3 0 3; do late_write_after_reap DIR $m 100; done` |

The two barrier batches ran without a uname/findmnt header, on the same container and mount as the run.sh
batches. run.sh now prints both.
