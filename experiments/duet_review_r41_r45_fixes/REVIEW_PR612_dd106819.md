# Duet re-review: PR 612 at `dd106819` (K2 gate 2 evidence, never merge)

- Head: `dd10681983d9d6b0db5f231856a8759b67e8575a`. Rechecked just before writing.
- Codex: APPROVE at `c04b198e` (21:40 UTC); no verdict at `dd106819`.
- Verdict: **HOLD** at `dd106819`. H-2 (zero key) is fixed; the key's other property, staying the same across restarts, is untested in both engines, and it is load-bearing for FM-6.

## Fixed (CONFIRMED)

- Rust `cargo test --release`: all pass. C++ `test_afr_r33`: passes. Our payload probe: "scan ok" for both the image and the control.
- Mutant "key always zero": Rust now fails `each_watermark_file_has_its_own_random_key`; C++ fails T39 (Fable's claim; we ran the Rust one, and the C++ one only combined with H-3's mutant).

## H-3: nothing tests that the key survives a restart that then writes (CONFIRMED)

| Engine | Mutant | Result |
|---|---|---|
| Rust | `Writer::open` takes a fresh `random_uuid()` instead of the file's key | **every test passes** |
| C++ | `open_watermark` sets `wm_key_ = random_uuid()` when the file already exists | **`test_afr_r33` passes** |

Why both pass: the new tests reopen and read the key back, but the reopen writes no new slot (W already equals the end), so the file still shows the old key.

Why it matters (INFERRED from the code): after such a restart, the next watermark write carries the new key. If that write is misdirected onto the newest records (FM-6), the file's newest valid slot still has the old key, and the FM-6 search only counts sectors with the file's key. The trace is ignored, and the newest acknowledged flush is lost silently: the case FM-6 exists to refuse.

Fix: in both engines, reopen, commit one more flush, then check the key is unchanged; better, run the FM-6 misdirected-write case right after a restart.

## Engine change at this head (read)

Rust `flush` now splits the watermark write and its sync so C7 can tell which failed; `durable_lsn` still moves only after both. Same order as before.
