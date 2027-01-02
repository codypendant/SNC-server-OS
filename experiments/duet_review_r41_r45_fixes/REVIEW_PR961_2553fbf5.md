# Duet review, 2027-01-02 ~06:56 UTC: #961 at 2553fbf5 (gate 1 tests + two Rust corrections): APPROVE (READ)
AFR-G-38 fix: adopt_map does set_map on every shard (team.each waits for all), then map_changed on every shard, so no
shard resends by a map another lacks. New follow-ups made in between route by the newer map, which receivers hold (as
the PR says). Directory syncs now come before files are written (make_dirs; parent synced after create_dir).
Fable broke on purpose the three rows first left unbroken (AFR-G-60, wait-lsn, seed no-checkpoint); each caught (comment
06:52:01, not rerun by Duet).
For Cody: the PR leaves a C++ defect untouched: with --control a node's new data directory is never synced into its
parent (tools/control.h:264), and shards create wal/ side by side, so a power cut right after a node's first start could
lose the whole new directory. Duet view: correct it in C++ as its own PR, like D-30/D-32.
Codex not posted at check time; CI running.
