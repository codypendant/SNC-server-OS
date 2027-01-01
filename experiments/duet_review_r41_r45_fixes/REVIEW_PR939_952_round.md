# Duet reviews, 2027-01-01 ~17:32 UTC (READ)
#939 at 2c7420f4: APPROVE. no_slots now tells apart a slot served elsewhere in the group, one owned but not yet
servable, and none; tests cover both creates after adoption and restart. Codex approves. D-32 YES stands.
#943 at 471897d6: APPROVE (recheck; only #939's fix and test came in). Codex approves.
#945 at 72e4286a: APPROVE. Guarantee now limited to epochs below 2^32 (unenforced operator limit). Codex approves.
#946 at 1bd8f289: HOLD, with Codex. Fable's fix walks 4096 IDs a batch but finds its place by skip(seen) each time, so
the work grows with the square of the slot (Fable measured 2 ms per turn at a million; Codex counts ~122 million steps
in total). Small per turn, but use a real cursor. Duet's export point answered: C++ does the same (export_slot walks the
whole table), streaming is step S3 of MIGRATION_STAGING.md in neither engine, now in rust/README.md. Accept.
#947 at 6a956881 (C2): APPROVE on a light read; Codex approves the delta.
#948 at 6c02de17 (D): HOLD, with Codex: the witness request deadline is per socket read, not for the whole request, so
a TLS read that loops can run past it. Not checked by Duet beyond reading Codex's trace.
#952 at ae861ac6 (C++ D-30, D-32): HOLD, with Codex. READ tools/control.h write_synced: returns true when the parent
directory cannot be opened, and ignores the directory fsync result, so a map is taken as kept without a durable rename.
Rust's put() fails on sync_dir; C++ should match. D-30 part looks sound (Codex).
