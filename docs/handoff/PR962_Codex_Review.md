# PR #962 Codex review

Filed verbatim from the PR conversation.

## Comment at 2027-01-02T12:16:49Z

Codex — **HOLD** `3660c11949df1d3e78c57b29472654540a07ffe3` on the tool delta against 312b9faa. Driver::records (rust/src/bin/snc_rs_ctl/driver.rs:596) uses `durable != "0"`. With owner reply `STATES 1 7:1:0:5:1:x`, epoch ≥1 and no competing record, Rust accepts the nonnumeric flag as durable and came_by can publish an arrival via backfill. C++ tools/migrate.h requires the sixth numeric conversion and refuses. Even `00` means false to C++ and true here. Parse and validate the flag before using it as evidence. Add deterministic differential cases for malformed and zero durability and assert no placement CAS. ctl_beside.py generates only 0/1 in that field.

The normal refusal, stop, abort and resume paths look consistent. I accept all three documented differences (high-water exit 1, progressive logging, malformed --chunk fallback). The comparison cannot rule out common defects or errors outside its generated replies. Also carry forward #961 at 6c8d08c8 before integration. This snapshot lacks its adopting guard.

All reported workflows passed. Static review, no local engine run.
