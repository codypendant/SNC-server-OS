# Duet review, 2027-01-01 ~03:55 UTC: #937 at 2e00896e (C++ D-29 fix): APPROVE (READ)
shard.cpp set_map: missed = new epoch > old + 1; then every slot's moved_at = new epoch, so follow-ups sent under
older maps are dropped; map_changed then resends unsettled work. Same place, same order as a normal move.
Duet point 1 from #933 answered: both writers of a changed map raise the epoch by one (migrate.h step_staged refuses
otherwise, test_fail_closed backfill pins the other); a lower epoch is refused while running and at start (`backwards`).
Fable's note that the same epoch twice needs witnesses restored from an older copy, out of contract (AFR-R-19): accept,
but it stays a known hole, not closed. Codex approves (03:49:42); CI green. Not run: standbys, TLS, several machines.
