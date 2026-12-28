# Entry questions of Rust Stage 2

Used by [RUST_STAGE2_DESIGN.md](../../docs/RUST_STAGE2_DESIGN.md). C++ and Rust of main `9531eca7`.

- `torn_flush.py`: a flush of 4.89 MiB, torn in 302 ways, once with plain and once with forged payloads. Readers: C++
  (`big_flush.cpp read`) and `read_log.rs`, built as an example of the crate in four forms: `today`; `none`, without the
  check at `wal.rs` `end + MAX_FLUSH`; `K`, Duet's `krule_probe.patch`; `closing`, with `closing_frame.patch` (rule C).
  `torn_flush.py BIG_FLUSH NAME=COMMAND ...`; output in `output_torn_flush.txt`.
- `missing_log.py BUILD [KILLS [SEED]]`: real `snc_server` processes; the proposed rule is computed from the files.
  `output_missing_log.txt` is seed 1. Seeds 2 and 3 gave the same results.
- `padding_jump.rs`: a client's field read as a log record after a tear inside a block (AFR-R-66), through the Rust
  engine and the C++ reader; `output_padding_jump.txt`.
- `cut_short.c`: ends a server at one chosen system call.
