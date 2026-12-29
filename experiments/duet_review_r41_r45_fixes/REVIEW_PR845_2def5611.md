# Duet review of #845 at 2def5611 (Stage 2 slice D: another number of shards), 2026-12-29 ~05:35 UTC
Short review per cody 2026-12-29 05:16 UTC: read the change, point findings to Fable; nothing built or run by Duet.
Codex: APPROVE at 2def5611 (04:45 UTC). CI at 2def5611: all checks completed; ran ones success (READ via check-runs API).
Verdict: APPROVE, with one case for Fable to run (below). If that case loses acknowledged data, this becomes a HOLD.

The last correction (READ): wal.rs reclaim, `if is_segment(...)` -> `if all || is_segment(...)`. With all=true (only from
Shard::recovered for streams shards..was that go, after recovery read them and after space::write of the superblock),
a segment is deleted when the NEXT file's NAME is <= the old checkpoint's start_lsn, without checking that file is a real
segment. Its purpose (per comment): a cut-short start can leave an all-zero newest segment that is_segment rejects.
Case for Fable (INFERRED, not run): a stream that goes holds a stray file named like a segment, whose name lies inside
the previous real segment's range and <= start_lsn (AFR-R-48 strays: kept by C++, "only a real segment ends the one
before it"). With all=true the real segment before it is deleted, though it holds records >= start_lsn. Kill after
reclaim and before the new checkpoint is durable; start again with the old and the new shard count, Rust and C++.
Expect a refusal or every object present; silent loss would be a finding. Suggested guard: with all, skip the header
check only for the LAST file of the stream (the cut-short zero segment), not for every next file.
Owner record (READ): adds cody's 04:09:42 UTC "Yes." to #837's two added start rules, citing the coordinator's question
and cost; consistent with Duet's 837 review. Duet's #837 test request is said to be included (not checked).
Rust repeating the C++ cut-short defect (AFR-R-65) (READ, PR body only): Rust starts 68 of 68 C++ cut-short states;
not rerun by Duet.
