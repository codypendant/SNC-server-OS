# AFR-R-53: stale checkpoint image under the current part header (reproduction)

Evidence for `docs/AFR_CKPT_STALE_IMAGE.md`. Run on main at `e6847c65` (2026-12-24), C++ Release build, three runs,
identical output (`output_cxx.txt`); Rust core once (`output_rust.txt`).

`repro.cpp` builds each history (checkpoint A, acknowledged changes, checkpoint B, clean stop), saves A's part and
manifest before B deletes them, builds the case's disk state by hand, recovers in a forked child and compares every
object with the acknowledged history. A run is a refusal only when the child dies by `SIGABRT` after a
`snc storage:` diagnostic. The table of cases and outcomes is in the doc, section 1.

`rust_check.rs` writes one account and a deposit, rewrites the superblock one generation later naming checkpoint 2
(CRC32C recomputed), and opens the directory.

Build and run: `docs/AFR_CKPT_STALE_IMAGE.md` section 8.
