# Entry questions of Rust Stage 2

Used by [RUST_STAGE2_DESIGN.md](../../docs/RUST_STAGE2_DESIGN.md). C++ and Rust of main `9531eca7`.

- `torn_flush.py`: a flush of 4.89 MiB, torn in 272 ways, given to three readers: C++ (`big_flush.cpp read`), Rust
  (`read_log.rs`, built as an example of the crate) and Rust without its check at `wal.rs` `end + MAX_FLUSH`.
  `torn_flush.py BIG_FLUSH NAME=COMMAND ...`; output in `output_torn_flush.txt`.
- `missing_log.py BUILD [KILLS [SEED]]`: real `snc_server` processes; the proposed rule is computed from the files.
  `output_missing_log.txt` is seed 1. Seeds 2 and 3 gave the same lines apart from the first.
- `unlink_exit.c`: ends a server right after it has removed a log segment.
