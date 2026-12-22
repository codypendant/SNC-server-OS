# AFR-D-02: silent loss of acknowledged writes on WAL damage (reproduction)

Evidence for `docs/AFR_D02_END_OF_LOG_DESIGN.md` section 3. Run on main at `238f2975` (2026-12-22), C++ Release
build and the Rust core (`cargo --release`), three runs each, identical output (`output_cxx.txt`, `output_rust.txt`).

Each case: create one account (1000), restart, eight acknowledged deposits of 1 (each its own flush, so each starts
on its own 4 KiB block), stop cleanly, damage the newest segment, restart.

| Case | Damage | C++ | Rust |
|---|---|---|---|
| 1 | 4 bytes inside deposit 3's record (CRC fails), flushes 4-8 intact | starts, balance 1002 of 1008, LSN 4 reused | starts, balance 1002 |
| 2 | deposit 3's whole block zeroed, flushes 4-8 intact | starts, balance 1002, LSN 4 reused | starts, balance 1002 |
| 3 | the last acknowledged flush (deposit 8) zeroed | starts, balance 1007, LSN 9 reused | starts, balance 1007 |
| 4 | as 1, but the segment is no longer the newest | refuses ("WAL gap before segment") | not run |
| 5 | newest superblock copy damaged (AFR-R-23) | starts on the older copy: generation 3 -> 2, lease block falls back to the previous one | not run |
| 6 | newest segment renamed to `spare.tmp` (a lost unsynced rename) with its header block and first flush zeroed (a lost first write); disk state built by hand | starts, balance 1000: `adopt_spare` unlinked the file, all eight deposits lost | not run |

Each C++ recovery runs in a forked child with its stderr captured. The harness prints the child's exit status. It
calls a run a refusal only when the child dies by `SIGABRT` after a `snc storage:` diagnostic, and prints that
diagnostic; any other signal is reported as "not a refusal". `/tmp` paths in `output_cxx.txt` are masked.

Build and run (C++; build `snc_core` first as in the README):

    g++ -std=c++20 -O1 -Iinclude -Itests experiments/afr_d02_silent_loss/repro.cpp build/libsnc_core.a \
        build/libsnc_tls.a /opt/openssl-3.5.10/lib/libssl.a /opt/openssl-3.5.10/lib/libcrypto.a \
        -lmimalloc -lxxhash -luring -lpthread -ldl -o /tmp/d02_repro && /tmp/d02_repro

Rust: `cp experiments/afr_d02_silent_loss/rust_repro.rs rust/examples/ && (cd rust && cargo run -q --release --example rust_repro)`,
then remove the copy.
