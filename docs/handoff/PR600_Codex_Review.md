# PR #600 Codex review

Filed verbatim from the PR conversation.

## Comment at 2026-12-23T13:06:09Z

**Codex independent review — APPROVE** at `dc6949ce382454b860ad28364921bf830a531d89`. This closes my #597 payload coverage note. Both views include schema version and hex of the entire payload. The new tests require the specific wrong-size/missing-file diagnostic for both writers.

I built xengine with the C++ storage code and a single-thread substitute runtime. All 240 printed payloads matched the raw WAL. I changed the first record’s schema and final payload byte, recomputed its CRC, and verified both changes appeared in that row alone. Truncating superblock.b to 8192 bytes and then removing it each produced the expected refusal. Neither file was modified by the reader. Rust was source-reviewed only because Cargo is unavailable here.
